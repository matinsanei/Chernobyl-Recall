mod agones;
mod anticheat;
mod api;
mod chat;
mod lobby;
mod matchmaker;
mod models;
mod moderation;
mod orchestrator;
mod store;
mod tickets;

use api::{create_router, AppState};
use chat::ChatHub;
use lobby::{LobbyEngine, PROTOCOL_VERSION};
use matchmaker::Matchmaker;
use moderation::ModerationEngine;
use orchestrator::ClusterOrchestrator;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use store::postgres::PostgresStore;
use store::sqlite::SqliteStore;
use store::DynStore;
use tickets::{TicketIssuer, TicketVerifier};
use tokio::time::Duration;
use tower_http::cors::{Any, CorsLayer};
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|a| a == "--healthcheck") {
        use std::io::{Read, Write};
        let addr = std::env::var("HTTP_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8088".to_string());
        let check_addr = addr.replace("0.0.0.0:", "127.0.0.1:");
        let mut stream = std::net::TcpStream::connect(&check_addr)?;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(2)))?;
        stream.write_all(b"GET /readyz HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
        let mut buf = [0u8; 64];
        let n = stream.read(&mut buf)?;
        let resp = std::str::from_utf8(&buf[..n]).unwrap_or("");
        if resp.contains("200 OK") {
            return Ok(());
        }
        std::process::exit(1);
    }

    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "deadzone_server=info,tower_http=info".into());
    if std::env::var("LOG_FORMAT").as_deref() == Ok("json") {
        tracing_subscriber::registry()
            .with(env_filter)
            .with(tracing_subscriber::fmt::layer().json())
            .init();
    } else {
        tracing_subscriber::registry()
            .with(env_filter)
            .with(tracing_subscriber::fmt::layer())
            .init();
    }

    info!("--------------------------------------------------");
    info!(" S.T.A.L.K.E.R. 2: Dead Zone Dedicated Master Core");
    info!(" High-Performance Headless Infrastructure Initializing");
    info!("--------------------------------------------------");

    let db_path = std::env::var("DB_PATH").unwrap_or_else(|_| "deadzone_cluster.db".to_string());
    let database_url = std::env::var("DATABASE_URL").ok();
    let http_bind_addr =
        std::env::var("HTTP_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8088".to_string());
    let udp_bind_ip = std::env::var("UDP_BIND_IP").unwrap_or_else(|_| "127.0.0.1".to_string());
    let udp_base_port: u16 = std::env::var("UDP_BASE_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7777);
    let max_players_per_lobby: usize = std::env::var("MAX_PLAYERS_PER_LOBBY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300);
    let shutdown_grace_secs: u64 = std::env::var("SHUTDOWN_GRACE_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    let agones_sdk_port: Option<u16> = std::env::var("AGONES_SDK_HTTP_PORT")
        .ok()
        .and_then(|v| v.parse().ok());
    let min_protocol_version: u16 = std::env::var("MIN_PROTOCOL_VERSION")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(PROTOCOL_VERSION);

    if let Ok(col_path) = std::env::var("COLLISION_DATA_PATH") {
        info!(
            "[GEOMETRY] External collision path configured: {}",
            col_path
        );
    } else {
        info!("[GEOMETRY] COLLISION_DATA_PATH unset; using synthetic AABB obstacles");
    }

    let store: DynStore = match database_url {
        Some(url) if url.starts_with("postgres://") || url.starts_with("postgresql://") => {
            Arc::new(PostgresStore::connect(&url).await?)
        }
        _ => Arc::new(SqliteStore::new(&db_path)?),
    };

    let ticket_issuer = match (
        std::env::var("TICKET_KEY_ID"),
        std::env::var("TICKET_SIGNING_PRIVATE_KEY"),
    ) {
        (Ok(kid), Ok(priv_b64)) => TicketIssuer::from_base64(kid, &priv_b64)?,
        _ => {
            info!("[SECURITY] TICKET_SIGNING_PRIVATE_KEY unset; using ephemeral Ed25519 keypair");
            TicketIssuer::generate_ephemeral()
        }
    };

    let require_signed_tickets = std::env::var("REQUIRE_SIGNED_TICKETS")
        .map(|v| v == "true" || v == "1")
        .unwrap_or(false);
    let ticket_verifier = if let Ok(pub_spec) = std::env::var("TICKET_VERIFY_PUBLIC_KEYS") {
        Some(TicketVerifier::from_env_spec(&pub_spec)?)
    } else if require_signed_tickets {
        Some(TicketVerifier::from_single_public_key(
            ticket_issuer.key_id(),
            &ticket_issuer.public_key_b64(),
        )?)
    } else {
        None
    };

    let default_game_host =
        std::env::var("DEFAULT_GAME_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let matchmaker = Matchmaker::new(
        store.clone(),
        max_players_per_lobby,
        default_game_host,
        udp_base_port,
    );
    let orchestrator = ClusterOrchestrator::new(store.clone(), udp_base_port);

    let mut num_lobbies: u32 = std::env::var("LOBBY_COUNT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    let mut tick_rate_hz: u32 = std::env::var("TICK_RATE_HZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60)
        .clamp(10, 120);
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--lobbies" && i + 1 < args.len() {
            num_lobbies = args[i + 1].parse().unwrap_or(num_lobbies).max(1);
            i += 2;
        } else if args[i] == "--tick-rate" && i + 1 < args.len() {
            tick_rate_hz = args[i + 1].parse().unwrap_or(tick_rate_hz).clamp(10, 120);
            i += 2;
        } else {
            i += 1;
        }
    }

    let draining = Arc::new(AtomicBool::new(false));
    let moderation = ModerationEngine::new(store.clone());
    let chat = ChatHub::new(store.clone());
    let mut lobbies = Vec::with_capacity(num_lobbies as usize);

    for idx in 0..num_lobbies {
        let lobby_id = idx + 1;
        let port = udp_base_port + idx as u16;
        let lobby = LobbyEngine::new(lobby_id, max_players_per_lobby, tick_rate_hz)
            .with_security(min_protocol_version, ticket_verifier.clone());
        let lobby_udp = lobby.clone();
        let bind_addr = format!("{}:{}", udp_bind_ip, port);
        tokio::spawn(async move {
            if let Err(e) = lobby_udp.run_udp_server(&bind_addr).await {
                tracing::error!("[LOBBY-{}] Fatal UDP server error: {}", lobby_id, e);
            }
        });
        lobbies.push(lobby);
    }

    if let Some(port) = agones_sdk_port {
        agones::spawn_agones_lifecycle(port);
    }

    let state = AppState {
        store: store.clone(),
        matchmaker: matchmaker.clone(),
        orchestrator: orchestrator.clone(),
        moderation,
        chat,
        lobbies: lobbies.clone(),
        ticket_issuer,
        min_protocol_version,
        draining: draining.clone(),
    };

    // Background Matchmaker loop: processes queue every 2 seconds via stateless DB claim
    let mm_clone = matchmaker.clone();
    let mm_draining = draining.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if mm_draining.load(Ordering::Relaxed) {
                break;
            }
            if let Ok(matches) = mm_clone.process_queue().await {
                for m in matches {
                    info!(
                        "[MATCH-DISPATCHER] Dispatched match {} to region {} ({} players)",
                        m.match_id,
                        m.region,
                        m.players.len()
                    );
                }
            }
        }
    });

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = create_router(state).layer(cors);

    let addr: SocketAddr = http_bind_addr.parse()?;
    info!(
        "[NETWORK] Master Core HTTP & WebSocket listening on http://{}",
        addr
    );

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(
            draining,
            lobbies,
            store,
            shutdown_grace_secs,
            agones_sdk_port,
        ))
        .await?;

    Ok(())
}

async fn shutdown_signal(
    draining: Arc<AtomicBool>,
    lobbies: Vec<LobbyEngine>,
    store: DynStore,
    grace_secs: u64,
    agones_sdk_port: Option<u16>,
) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => info!("[SHUTDOWN] Received SIGINT, starting graceful drain..."),
        _ = terminate => info!("[SHUTDOWN] Received SIGTERM, starting graceful drain..."),
    }

    draining.store(true, Ordering::SeqCst);
    for lobby in &lobbies {
        lobby.begin_drain();
    }

    let wait_ms = (grace_secs.min(2) * 1000).max(200);
    tokio::time::sleep(Duration::from_millis(wait_ms)).await;

    if let Err(e) = store.checkpoint().await {
        tracing::warn!("[SHUTDOWN] Store checkpoint warning: {}", e);
    } else {
        info!("[SHUTDOWN] Store checkpointed cleanly.");
    }

    if let Some(port) = agones_sdk_port {
        let _ = agones::post_sdk(port, "/shutdown").await;
    }
}
