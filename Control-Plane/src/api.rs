use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::chat::ChatHub;
use crate::lobby::{LobbyEngine, LobbyTelemetry};
use crate::matchmaker::Matchmaker;
use crate::models::*;
use crate::moderation::ModerationEngine;
use crate::orchestrator::ClusterOrchestrator;
use crate::store::DynStore;
use crate::tickets::TicketIssuer;

#[derive(Clone)]
pub struct AppState {
    pub store: DynStore,
    pub matchmaker: Matchmaker,
    pub orchestrator: ClusterOrchestrator,
    pub moderation: ModerationEngine,
    pub chat: ChatHub,
    pub lobbies: Vec<LobbyEngine>,
    pub ticket_issuer: TicketIssuer,
    pub min_protocol_version: u16,
    pub draining: Arc<AtomicBool>,
}

pub fn create_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health_check))
        .route("/healthz", get(health_check))
        .route("/readyz", get(readiness_check))
        .route("/api/auth/login", post(login_handler))
        .route("/api/servers/list", get(list_servers_handler))
        .route("/api/admin/servers/scale", post(scale_server_handler))
        .route("/api/matchmaking/queue", post(enqueue_matchmaking_handler))
        .route("/api/matchmaking/status", get(get_queue_status_handler))
        .route("/api/matchmaking/cancel", post(cancel_matchmaking_handler))
        .route("/api/matches/result", post(submit_match_result_handler))
        .route("/api/loadout/get", get(get_loadout_handler))
        .route("/api/loadout/save", post(save_loadout_handler))
        .route("/api/reports/submit", post(submit_report_handler))
        .route("/api/admin/bans/create", post(create_ban_handler))
        .route("/api/chat/messages", get(get_chat_history_handler))
        .route("/api/chat/send", post(send_chat_message_handler))
        .route("/ws/chat", get(ws_chat_handler))
        .route("/api/lobbies", get(get_lobby_telemetry_handler))
        .route("/metrics", get(prometheus_metrics_handler))
        .with_state(state)
}

async fn health_check() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "OPERATIONAL",
        "service": "S.T.A.L.K.E.R. 2: Dead Zone Master Core",
        "timestamp": chrono::Utc::now().to_rfc3339()
    }))
}

async fn readiness_check(State(state): State<AppState>) -> impl IntoResponse {
    if state.draining.load(Ordering::Relaxed) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "status": "DRAINING" })),
        );
    }
    match state.store.ping().await {
        Ok(()) => (
            StatusCode::OK,
            Json(serde_json::json!({ "status": "READY" })),
        ),
        Err(e) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "status": "NOT_READY", "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
struct LoginRequest {
    callsign: String,
    faction: String,
    hwid: String,
    ip_address: String,
    protocol_version: Option<u16>,
}

#[derive(Serialize)]
struct LoginResponse {
    account: Account,
    ban_status: BanCheckResult,
    active_servers: Vec<GameServerInstance>,
}

async fn login_handler(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, (StatusCode, String)> {
    if let Some(ver) = req.protocol_version {
        if ver < state.min_protocol_version {
            return Err((
                StatusCode::UPGRADE_REQUIRED,
                format!(
                    "UPDATE_REQUIRED: Client protocol {} < minimum {}",
                    ver, state.min_protocol_version
                ),
            ));
        }
    }

    let hw_ban = state
        .moderation
        .check_client_authorization("", &req.hwid, &req.ip_address)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if hw_ban.is_banned {
        return Err((
            StatusCode::FORBIDDEN,
            format!(
                "ACCESS_DENIED: Hardware or network banned. Reason: {:?}",
                hw_ban.reason
            ),
        ));
    }

    if let Some(existing) = state
        .store
        .get_account_by_callsign(&req.callsign)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    {
        let acc_ban = state
            .moderation
            .check_client_authorization(&existing.id, &req.hwid, &req.ip_address)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

        if acc_ban.is_banned || existing.is_banned {
            return Err((
                StatusCode::FORBIDDEN,
                format!(
                    "ACCESS_DENIED: Account banned. Reason: {:?}",
                    acc_ban.reason
                ),
            ));
        }

        let active_servers = state.orchestrator.get_cluster_snapshot().await;
        return Ok(Json(LoginResponse {
            account: existing,
            ban_status: acc_ban,
            active_servers,
        }));
    }

    let account = state
        .store
        .get_or_create_account(&req.callsign, &req.faction, &req.hwid, &req.ip_address)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let active_servers = state.orchestrator.get_cluster_snapshot().await;

    Ok(Json(LoginResponse {
        account,
        ban_status: hw_ban,
        active_servers,
    }))
}

async fn list_servers_handler(State(state): State<AppState>) -> Json<Vec<GameServerInstance>> {
    Json(state.orchestrator.get_cluster_snapshot().await)
}

#[derive(Deserialize)]
struct ScaleRequest {
    region: String,
}

async fn scale_server_handler(
    State(state): State<AppState>,
    Json(req): Json<ScaleRequest>,
) -> Result<Json<GameServerInstance>, (StatusCode, String)> {
    let instance = state
        .orchestrator
        .spawn_server_instance(&req.region)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(instance))
}

#[derive(Deserialize)]
struct QueueRequest {
    account_id: String,
    callsign: String,
    mmr: i32,
    region: String,
    party_size: Option<u32>,
}

async fn enqueue_matchmaking_handler(
    State(state): State<AppState>,
    Json(req): Json<QueueRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let ticket = MatchTicket {
        ticket_id: format!("tkt-{}", uuid::Uuid::new_v4()),
        account_id: req.account_id,
        callsign: req.callsign,
        mmr: req.mmr,
        preferred_region: req.region.clone(),
        party_size: req.party_size.unwrap_or(1),
        queued_at: chrono::Utc::now().timestamp(),
    };

    let ticket_id = state
        .matchmaker
        .enqueue_ticket(ticket)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state.orchestrator.evaluate_autoscaling(&req.region).await;

    Ok(Json(serde_json::json!({
        "status": "QUEUED",
        "ticket_id": ticket_id
    })))
}

#[derive(Deserialize)]
struct QueueStatusQuery {
    account_id: String,
}

async fn get_queue_status_handler(
    State(state): State<AppState>,
    Query(query): Query<QueueStatusQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let (is_queued, position, assignment) = state
        .matchmaker
        .get_queue_status(&query.account_id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (match_id, signed_ticket) = match &assignment {
        Some(a) => {
            let tkt = state
                .ticket_issuer
                .issue(&a.match_id, &query.account_id, a.lobby_id, 120);
            (Some(a.match_id.clone()), Some(tkt))
        }
        None => (None, None),
    };

    Ok(Json(serde_json::json!({
        "is_queued": is_queued,
        "position": position,
        "match_id": match_id,
        "assignment": assignment,
        "ticket": signed_ticket
    })))
}

#[derive(Deserialize)]
struct CancelQueueRequest {
    account_id: String,
}

async fn cancel_matchmaking_handler(
    State(state): State<AppState>,
    Json(req): Json<CancelQueueRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let cancelled = state
        .matchmaker
        .cancel_ticket(&req.account_id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(serde_json::json!({ "cancelled": cancelled })))
}

async fn submit_match_result_handler(
    State(state): State<AppState>,
    Json(req): Json<MatchResultPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let inserted = state
        .store
        .submit_match_result(&req)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(serde_json::json!({
        "match_id": req.match_id,
        "status": if inserted { "RECORDED" } else { "ALREADY_RECORDED" },
        "idempotent_duplicate": !inserted
    })))
}

#[derive(Deserialize)]
struct LoadoutQuery {
    account_id: String,
}

async fn get_loadout_handler(
    State(state): State<AppState>,
    Query(query): Query<LoadoutQuery>,
) -> Result<Json<Loadout>, (StatusCode, String)> {
    let loadout = state
        .store
        .get_loadout(&query.account_id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Loadout not found".to_string()))?;
    Ok(Json(loadout))
}

#[derive(Deserialize)]
struct SaveLoadoutRequest {
    account_id: String,
    primary_weapon: String,
    secondary_weapon: String,
    armor_suit: String,
    anomaly_detector: String,
    attachments_json: String,
}

async fn save_loadout_handler(
    State(state): State<AppState>,
    Json(req): Json<SaveLoadoutRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let updated = state
        .store
        .update_loadout(
            &req.account_id,
            &req.primary_weapon,
            &req.secondary_weapon,
            &req.armor_suit,
            &req.anomaly_detector,
            &req.attachments_json,
        )
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if !updated {
        return Err((
            StatusCode::NOT_FOUND,
            "Account loadout not found".to_string(),
        ));
    }

    Ok(Json(
        serde_json::json!({ "status": "LOADOUT_SYNCHRONIZED" }),
    ))
}

#[derive(Deserialize)]
struct SubmitReportRequest {
    reporter_id: String,
    reported_id: String,
    reason: String,
    details: String,
    match_id: Option<String>,
}

async fn submit_report_handler(
    State(state): State<AppState>,
    Json(req): Json<SubmitReportRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let report_id = state
        .moderation
        .submit_report(
            &req.reporter_id,
            &req.reported_id,
            &req.reason,
            &req.details,
            req.match_id.as_deref(),
        )
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(
        serde_json::json!({ "report_id": report_id, "status": "RECORDED" }),
    ))
}

#[derive(Deserialize)]
struct CreateBanRequest {
    target_id: String,
    hwid: Option<String>,
    ip_address: Option<String>,
    ban_type: String,
    reason: String,
    issued_by: String,
    duration_hours: Option<i64>,
}

async fn create_ban_handler(
    State(state): State<AppState>,
    Json(req): Json<CreateBanRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let ban_id = state
        .moderation
        .apply_security_ban(
            &req.target_id,
            req.hwid.as_deref(),
            req.ip_address.as_deref(),
            &req.ban_type,
            &req.reason,
            &req.issued_by,
            req.duration_hours,
        )
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(
        serde_json::json!({ "ban_id": ban_id, "status": "ENFORCED" }),
    ))
}

#[derive(Deserialize)]
struct ChatHistoryQuery {
    channel_type: String,
    channel_id: String,
    limit: Option<u32>,
}

async fn get_chat_history_handler(
    State(state): State<AppState>,
    Query(query): Query<ChatHistoryQuery>,
) -> Result<Json<Vec<ChatMessagePayload>>, (StatusCode, String)> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let messages = state
        .store
        .get_recent_chat(&query.channel_type, &query.channel_id, limit)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(messages))
}

#[derive(Deserialize)]
struct SendChatRequest {
    channel_type: String,
    channel_id: String,
    sender_id: String,
    callsign: String,
    faction: String,
    content: String,
}

async fn send_chat_message_handler(
    State(state): State<AppState>,
    Json(req): Json<SendChatRequest>,
) -> Result<Json<ChatMessagePayload>, (StatusCode, String)> {
    let payload = state
        .chat
        .broadcast_message(
            &req.channel_type,
            &req.channel_id,
            &req.sender_id,
            &req.callsign,
            &req.faction,
            &req.content,
        )
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    Ok(Json(payload))
}

#[derive(Deserialize)]
struct WsChatQuery {
    channel_type: Option<String>,
    channel_id: Option<String>,
}

async fn ws_chat_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(query): Query<WsChatQuery>,
) -> impl IntoResponse {
    let channel_type = query.channel_type.unwrap_or_else(|| "GLOBAL".to_string());
    let channel_id = query
        .channel_id
        .unwrap_or_else(|| "zone-global".to_string());
    ws.on_upgrade(move |socket| handle_ws_chat(socket, state, channel_type, channel_id))
}

async fn handle_ws_chat(
    mut socket: WebSocket,
    state: AppState,
    channel_type: String,
    channel_id: String,
) {
    let mut rx = state.chat.subscribe(&channel_type, &channel_id);
    while let Ok(msg) = rx.recv().await {
        if let Ok(json_str) = serde_json::to_string(&msg) {
            if socket.send(Message::Text(json_str)).await.is_err() {
                break;
            }
        }
    }
}

async fn get_lobby_telemetry_handler(State(state): State<AppState>) -> Json<Vec<LobbyTelemetry>> {
    Json(state.lobbies.iter().map(|l| l.get_telemetry()).collect())
}

async fn prometheus_metrics_handler(State(state): State<AppState>) -> impl IntoResponse {
    use std::fmt::Write;
    let mut out = String::with_capacity(2048);
    let draining_val = u8::from(state.draining.load(Ordering::Relaxed));
    let _ = writeln!(
        out,
        "# HELP deadzone_control_plane_draining Whether node is draining (1=yes, 0=no)\n# TYPE deadzone_control_plane_draining gauge\ndeadzone_control_plane_draining {draining_val}"
    );

    for l in &state.lobbies {
        let t = l.get_telemetry();
        let id = t.lobby_id;
        let _ = writeln!(
            out,
            "deadzone_lobby_active_players{{lobby_id=\"{id}\"}} {}",
            t.active_players
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_tick_duration_microseconds_avg{{lobby_id=\"{id}\"}} {:.2}",
            t.avg_tick_us
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_tick_duration_microseconds_p95{{lobby_id=\"{id}\"}} {}",
            t.p95_tick_us
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_tick_duration_microseconds_p99{{lobby_id=\"{id}\"}} {}",
            t.p99_tick_us
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_tick_duration_microseconds_max{{lobby_id=\"{id}\"}} {}",
            t.max_tick_us
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_tick_overruns_total{{lobby_id=\"{id}\"}} {}",
            t.tick_overruns
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_packets_in_total{{lobby_id=\"{id}\"}} {}",
            t.packets_in_total
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_packets_out_total{{lobby_id=\"{id}\"}} {}",
            t.packets_out_total
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_shots_fired_total{{lobby_id=\"{id}\"}} {}",
            t.shots_fired_total
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_hits_total{{lobby_id=\"{id}\"}} {}",
            t.hits_total
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_dropped_malformed_total{{lobby_id=\"{id}\"}} {}",
            t.dropped_malformed
        );
        let _ = writeln!(
            out,
            "deadzone_lobby_dropped_ratelimit_total{{lobby_id=\"{id}\"}} {}",
            t.dropped_ratelimit
        );
    }

    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        out,
    )
}
