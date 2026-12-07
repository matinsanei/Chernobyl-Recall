use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::{HeaderMap, StatusCode},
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
use crate::tickets::{AntiCheatAttestation, SessionClaims, TicketIssuer};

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
        .route("/api/auth/register", post(register_handler))
        .route("/api/auth/login", post(login_handler))
        .route("/api/auth/me", get(auth_me_handler))
        .route("/api/clans/list", get(list_clans_handler))
        .route("/api/clans/create", post(create_clan_handler))
        .route("/api/clans/join", post(join_clan_handler))
        .route("/api/clans/leave", post(leave_clan_handler))
        .route("/api/clans/server/heartbeat", post(clan_heartbeat_handler))
        .route("/api/anticheat/attest", post(anticheat_attest_handler))
        .route("/api/anticheat/verify", post(anticheat_verify_handler))
        .route("/api/anticheat/flags", get(anticheat_flags_handler))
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
struct RegisterRequest {
    callsign: String,
    password: String,
    #[serde(default = "default_faction")]
    faction: String,
    #[serde(default = "default_hwid")]
    hwid: String,
    #[serde(default = "default_ip")]
    ip_address: String,
    protocol_version: Option<u16>,
}

#[derive(Deserialize)]
struct LoginRequest {
    callsign: String,
    password: Option<String>,
    #[serde(default = "default_faction")]
    faction: String,
    #[serde(default = "default_hwid")]
    hwid: String,
    #[serde(default = "default_ip")]
    ip_address: String,
    protocol_version: Option<u16>,
}

fn default_faction() -> String {
    "Loners".to_string()
}

fn default_hwid() -> String {
    "HWID-LAUNCHER-CLIENT".to_string()
}

fn default_ip() -> String {
    "127.0.0.1".to_string()
}

#[derive(Serialize)]
struct LoginResponse {
    account: Account,
    session_token: String,
    ban_status: BanCheckResult,
    active_servers: Vec<GameServerInstance>,
}

fn extract_bearer_claims(
    headers: &HeaderMap,
    issuer: &TicketIssuer,
) -> Result<SessionClaims, (StatusCode, String)> {
    let auth_val = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or((
            StatusCode::UNAUTHORIZED,
            "MISSING_AUTHORIZATION_HEADER".to_string(),
        ))?;
    let token = auth_val
        .strip_prefix("Bearer ")
        .or_else(|| auth_val.strip_prefix("bearer "))
        .ok_or((
            StatusCode::UNAUTHORIZED,
            "INVALID_AUTHORIZATION_SCHEME".to_string(),
        ))?;
    let now = chrono::Utc::now().timestamp();
    issuer
        .verify_session(token, now)
        .map_err(|e| (StatusCode::UNAUTHORIZED, format!("INVALID_SESSION: {e}")))
}

async fn register_handler(
    State(state): State<AppState>,
    Json(req): Json<RegisterRequest>,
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

    let callsign = req.callsign.trim();
    if callsign.len() < 3
        || callsign.len() > 24
        || !callsign
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "INVALID_CALLSIGN: Must be 3-24 chars [A-Za-z0-9_-]".to_string(),
        ));
    }
    if req.password.len() < 6 || req.password.len() > 128 {
        return Err((
            StatusCode::BAD_REQUEST,
            "INVALID_PASSWORD: Must be 6-128 characters".to_string(),
        ));
    }

    let hw_ban = state
        .moderation
        .check_client_authorization("", &req.hwid, &req.ip_address)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if hw_ban.is_banned {
        return Err((
            StatusCode::FORBIDDEN,
            format!("ACCESS_DENIED: Hardware banned: {:?}", hw_ban.reason),
        ));
    }

    if state
        .store
        .get_account_by_callsign(callsign)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .is_some()
    {
        return Err((StatusCode::CONFLICT, "CALLSIGN_ALREADY_EXISTS".to_string()));
    }

    let salt = SaltString::generate(&mut OsRng);
    let password_hash = Argon2::default()
        .hash_password(req.password.as_bytes(), &salt)
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("HASH_ERROR: {e}"),
            )
        })?
        .to_string();

    let account = state
        .store
        .register_account(
            callsign,
            &password_hash,
            &req.faction,
            &req.hwid,
            &req.ip_address,
        )
        .await
        .map_err(|e| (StatusCode::CONFLICT, e.to_string()))?;

    let session_token = state
        .ticket_issuer
        .issue_session(&account.id, &account.callsign, 86_400);
    let active_servers = state.orchestrator.get_cluster_snapshot().await;

    Ok(Json(LoginResponse {
        account,
        session_token,
        ban_status: hw_ban,
        active_servers,
    }))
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

    if let Some((existing, stored_hash)) = state
        .store
        .authenticate_account(&req.callsign)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    {
        if let Some(hash_str) = stored_hash {
            let pw = req.password.as_deref().ok_or((
                StatusCode::UNAUTHORIZED,
                "PASSWORD_REQUIRED_FOR_ACCOUNT".to_string(),
            ))?;
            let parsed_hash = PasswordHash::new(&hash_str).map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INVALID_STORED_PASSWORD_HASH".to_string(),
                )
            })?;
            Argon2::default()
                .verify_password(pw.as_bytes(), &parsed_hash)
                .map_err(|_| (StatusCode::UNAUTHORIZED, "INVALID_CREDENTIALS".to_string()))?;
        }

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

        let session_token =
            state
                .ticket_issuer
                .issue_session(&existing.id, &existing.callsign, 86_400);
        let active_servers = state.orchestrator.get_cluster_snapshot().await;
        return Ok(Json(LoginResponse {
            account: existing,
            session_token,
            ban_status: acc_ban,
            active_servers,
        }));
    }

    if req.password.is_some() {
        return Err((
            StatusCode::UNAUTHORIZED,
            "ACCOUNT_NOT_FOUND_REGISTER_FIRST".to_string(),
        ));
    }

    let account = state
        .store
        .get_or_create_account(&req.callsign, &req.faction, &req.hwid, &req.ip_address)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let session_token = state
        .ticket_issuer
        .issue_session(&account.id, &account.callsign, 86_400);
    let active_servers = state.orchestrator.get_cluster_snapshot().await;

    Ok(Json(LoginResponse {
        account,
        session_token,
        ban_status: hw_ban,
        active_servers,
    }))
}

async fn auth_me_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Account>, (StatusCode, String)> {
    let claims = extract_bearer_claims(&headers, &state.ticket_issuer)?;
    let acc = state
        .store
        .get_account_by_id(&claims.account_id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "ACCOUNT_NOT_FOUND".to_string()))?;
    Ok(Json(acc))
}

#[derive(Deserialize)]
struct CreateClanRequest {
    name: String,
    tag: String,
    #[serde(default = "default_faction")]
    faction: String,
    server_host: String,
    server_port: u16,
    #[serde(default = "default_clan_region")]
    server_region: String,
    #[serde(default = "default_clan_mode")]
    game_mode: String,
    #[serde(default)]
    ed25519_pubkey: String,
}

fn default_clan_region() -> String {
    "EU_CENTRAL".to_string()
}

fn default_clan_mode() -> String {
    "FIVEM_BR".to_string()
}

#[derive(Deserialize)]
struct JoinClanRequest {
    clan_id: String,
}

#[derive(Deserialize)]
struct ClanHeartbeatRequest {
    clan_id: String,
    host: String,
    port: u16,
    game_mode: String,
    current_players: u32,
    max_players: u32,
}

async fn list_clans_handler(
    State(state): State<AppState>,
) -> Result<Json<Vec<Clan>>, (StatusCode, String)> {
    let clans = state
        .store
        .list_clans()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(clans))
}

async fn create_clan_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateClanRequest>,
) -> Result<Json<Clan>, (StatusCode, String)> {
    let claims = extract_bearer_claims(&headers, &state.ticket_issuer)?;
    let name = req.name.trim();
    let tag = req.tag.trim();
    if name.len() < 3 || name.len() > 32 {
        return Err((
            StatusCode::BAD_REQUEST,
            "INVALID_CLAN_NAME: Must be 3-32 characters".to_string(),
        ));
    }
    if tag.len() < 2 || tag.len() > 6 || !tag.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err((
            StatusCode::BAD_REQUEST,
            "INVALID_CLAN_TAG: Must be 2-6 alphanumeric chars".to_string(),
        ));
    }
    let clan = state
        .store
        .create_clan(
            name,
            tag,
            &claims.account_id,
            req.faction.trim(),
            req.server_host.trim(),
            req.server_port,
            req.server_region.trim(),
            req.game_mode.trim(),
            req.ed25519_pubkey.trim(),
        )
        .await
        .map_err(|e| (StatusCode::CONFLICT, e.to_string()))?;
    Ok(Json(clan))
}

async fn join_clan_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<JoinClanRequest>,
) -> Result<Json<Clan>, (StatusCode, String)> {
    let claims = extract_bearer_claims(&headers, &state.ticket_issuer)?;
    let clan = state
        .store
        .join_clan(&req.clan_id, &claims.account_id)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(clan))
}

async fn leave_clan_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let claims = extract_bearer_claims(&headers, &state.ticket_issuer)?;
    let left = state
        .store
        .leave_clan(&claims.account_id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "left": left })))
}

async fn clan_heartbeat_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ClanHeartbeatRequest>,
) -> Result<Json<Clan>, (StatusCode, String)> {
    let claims = extract_bearer_claims(&headers, &state.ticket_issuer)?;
    let clan = state
        .store
        .update_clan_server_heartbeat(
            &req.clan_id,
            &claims.account_id,
            req.host.trim(),
            req.port,
            req.game_mode.trim(),
            req.current_players,
            req.max_players,
        )
        .await
        .map_err(|e| (StatusCode::FORBIDDEN, e.to_string()))?;
    Ok(Json(clan))
}

#[derive(Deserialize)]
struct AntiCheatAttestRequest {
    client_hash: String,
    integrity_ok: bool,
}

async fn anticheat_attest_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AntiCheatAttestRequest>,
) -> Result<Json<AntiCheatAttestation>, (StatusCode, String)> {
    let claims = extract_bearer_claims(&headers, &state.ticket_issuer)?;
    if !req.integrity_ok {
        let _ = state
            .store
            .insert_anticheat_flag(
                &claims.account_id,
                0,
                "INTEGRITY_MISMATCH",
                "HIGH",
                &format!("hash={}", req.client_hash),
            )
            .await;
    }
    let att = state.ticket_issuer.issue_anticheat_attestation(
        &claims.account_id,
        req.client_hash.trim(),
        req.integrity_ok,
        600,
    );
    Ok(Json(att))
}

async fn anticheat_verify_handler(
    State(state): State<AppState>,
    Json(att): Json<AntiCheatAttestation>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let now = chrono::Utc::now().timestamp();
    match state.ticket_issuer.verify_anticheat_attestation(&att, now) {
        Ok(()) => Ok(Json(serde_json::json!({
            "valid": true,
            "integrity_ok": att.integrity_ok,
            "account_id": att.account_id
        }))),
        Err(e) => Err((
            StatusCode::UNAUTHORIZED,
            format!("INVALID_ATTESTATION: {e}"),
        )),
    }
}

async fn anticheat_flags_handler(
    State(state): State<AppState>,
) -> Result<Json<Vec<AntiCheatFlag>>, (StatusCode, String)> {
    let flags = state
        .store
        .get_anticheat_flags(50)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(flags))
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
        let _ = writeln!(
            out,
            "deadzone_lobby_anticheat_violations_total{{lobby_id=\"{id}\"}} {}",
            t.anticheat_violations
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
