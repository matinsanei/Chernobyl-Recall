use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use deadzone_server::api::{create_router, AppState};
use deadzone_server::chat::ChatHub;
use deadzone_server::lobby::{
    LobbyEngine, PKT_CHALLENGE, PKT_HANDSHAKE, PKT_HANDSHAKE_ACK, PKT_HANDSHAKE_COMPLETE,
    PKT_STATE_SNAPSHOT, PKT_TRANSFORM, PROTOCOL_VERSION,
};
use deadzone_server::matchmaker::Matchmaker;
use deadzone_server::moderation::ModerationEngine;
use deadzone_server::orchestrator::ClusterOrchestrator;
use deadzone_server::store::sqlite::SqliteStore;
use deadzone_server::store::DynStore;
use deadzone_server::tickets::{TicketIssuer, TicketVerifier};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::time::timeout;

async fn http_request(addr: std::net::SocketAddr, req: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.expect("connect HTTP");
    stream.write_all(req.as_bytes()).await.expect("write HTTP");
    let mut buf = Vec::with_capacity(4096);
    let _ = timeout(Duration::from_secs(2), stream.read_to_end(&mut buf)).await;
    String::from_utf8_lossy(&buf).to_string()
}

async fn handshake_player(
    client: &UdpSocket,
    issuer: &TicketIssuer,
    player_id: u32,
    lobby_id: u32,
) {
    let ticket = issuer.issue(
        &format!("match-e2e-{player_id}"),
        &format!("acct-e2e-{player_id}"),
        lobby_id,
        60,
    );
    let ticket_bytes = serde_json::to_vec(&ticket).expect("serialize ticket");

    let mut hello = [0u8; 9];
    hello[0] = PKT_HANDSHAKE;
    hello[1..5].copy_from_slice(&player_id.to_le_bytes());
    hello[5..9].copy_from_slice(&lobby_id.to_le_bytes());
    client.send(&hello).await.expect("send PKT_HANDSHAKE");

    let mut buf = [0u8; 1024];
    let n = timeout(Duration::from_secs(2), client.recv(&mut buf))
        .await
        .expect("challenge timeout")
        .expect("recv challenge");
    assert_eq!(n, 27);
    assert_eq!(buf[0], PKT_CHALLENGE);
    let cookie = &buf[3..19];

    let mut complete = Vec::with_capacity(29 + ticket_bytes.len());
    complete.push(PKT_HANDSHAKE_COMPLETE);
    complete.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    complete.extend_from_slice(&player_id.to_le_bytes());
    complete.extend_from_slice(&lobby_id.to_le_bytes());
    complete.extend_from_slice(cookie);
    complete.extend_from_slice(&(ticket_bytes.len() as u16).to_le_bytes());
    complete.extend_from_slice(&ticket_bytes);
    client
        .send(&complete)
        .await
        .expect("send PKT_HANDSHAKE_COMPLETE");

    let n_ack = timeout(Duration::from_secs(2), client.recv(&mut buf))
        .await
        .expect("ack timeout")
        .expect("recv ack");
    assert_eq!(n_ack, 21);
    assert_eq!(buf[0], PKT_HANDSHAKE_ACK);
    assert_eq!(u32::from_le_bytes(buf[1..5].try_into().unwrap()), player_id);
}

fn build_transform_pkt(
    player_id: u32,
    seq: u32,
    client_ts_us: u64,
    x: f32,
    y: f32,
    z: f32,
) -> [u8; 50] {
    let mut pkt = [0u8; 50];
    pkt[0] = PKT_TRANSFORM;
    pkt[1..5].copy_from_slice(&player_id.to_le_bytes());
    pkt[5..9].copy_from_slice(&seq.to_le_bytes());
    pkt[9..17].copy_from_slice(&client_ts_us.to_le_bytes());
    pkt[17..21].copy_from_slice(&x.to_le_bytes());
    pkt[21..25].copy_from_slice(&y.to_le_bytes());
    pkt[25..29].copy_from_slice(&z.to_le_bytes());
    pkt
}

async fn recv_snapshot_actor_pos(
    client: &UdpSocket,
    target_id: u32,
    expected_x: f32,
) -> (f32, f32, f32) {
    let mut buf = [0u8; 2048];
    timeout(Duration::from_secs(3), async {
        loop {
            let n = client.recv(&mut buf).await.expect("recv snapshot");
            if n < 19 || buf[0] != PKT_STATE_SNAPSHOT {
                continue;
            }
            let count = u16::from_le_bytes(buf[17..19].try_into().unwrap()) as usize;
            if n < 19 + count * 25 {
                continue;
            }
            for i in 0..count {
                let off = 19 + i * 25;
                let id = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
                if id == target_id {
                    let x = f32::from_le_bytes(buf[off + 4..off + 8].try_into().unwrap());
                    let y = f32::from_le_bytes(buf[off + 8..off + 12].try_into().unwrap());
                    let z = f32::from_le_bytes(buf[off + 12..off + 16].try_into().unwrap());
                    if (x - expected_x).abs() < 1e-3 {
                        return (x, y, z);
                    }
                }
            }
        }
    })
    .await
    .expect("timed out waiting for snapshot actor position")
}

#[tokio::test]
async fn e2e_http_auth_ticket_and_udp_lobby_loopback() {
    let store: DynStore = Arc::new(SqliteStore::new(":memory:").expect("sqlite memory"));
    let issuer = TicketIssuer::generate_ephemeral();
    let verifier =
        TicketVerifier::from_single_public_key(issuer.key_id(), &issuer.public_key_b64())
            .expect("verifier");

    let lobby = LobbyEngine::new(1, 300, 60).with_security(PROTOCOL_VERSION, Some(verifier));
    let udp_socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("bind UDP"));
    let udp_addr = udp_socket.local_addr().expect("udp local addr");
    let udp_handle = tokio::spawn(lobby.clone().run_udp_on_socket(udp_socket));

    let state = AppState {
        store: store.clone(),
        matchmaker: Matchmaker::new(store.clone(), 300, "127.0.0.1".to_string(), udp_addr.port()),
        orchestrator: ClusterOrchestrator::new(store.clone(), udp_addr.port()),
        moderation: ModerationEngine::new(store.clone()),
        chat: ChatHub::new(store.clone()),
        lobbies: vec![lobby.clone()],
        ticket_issuer: issuer.clone(),
        min_protocol_version: PROTOCOL_VERSION,
        draining: Arc::new(AtomicBool::new(false)),
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind TCP");
    let http_addr = listener.local_addr().expect("http local addr");
    let app = create_router(state);
    let http_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    // 1. Verify HTTP /readyz and account registration
    let ready_resp = http_request(
        http_addr,
        "GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(
        ready_resp.contains("200 OK"),
        "expected 200 OK from /readyz, got: {ready_resp}"
    );

    let reg_body = r#"{"callsign":"StrelokE2E","password":"StrongPassword!123"}"#;
    let reg_req = format!(
        "POST /api/auth/register HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        reg_body.len(),
        reg_body
    );
    let reg_resp = http_request(http_addr, &reg_req).await;
    assert!(
        reg_resp.contains("200 OK") || reg_resp.contains("201 Created"),
        "expected auth register success, got: {reg_resp}"
    );

    // 2. Mint Ed25519 AllocationTicket & perform 2-step UDP challenge/ack handshake
    let client = UdpSocket::bind("127.0.0.1:0").await.expect("client UDP");
    client.connect(udp_addr).await.expect("connect UDP");
    let player_id: u32 = 42;
    let lobby_id: u32 = 1;
    handshake_player(&client, &issuer, player_id, lobby_id).await;

    // 3. Send PKT_TRANSFORM and verify PKT_STATE_SNAPSHOT egress + zero AC violations
    let xform = build_transform_pkt(player_id, 1, 1000, 12.0, 18.0, 10.0);
    client.send(&xform).await.expect("send PKT_TRANSFORM");

    let mut buf = [0u8; 1024];
    let n_snap = timeout(Duration::from_secs(2), client.recv(&mut buf))
        .await
        .expect("snapshot timeout")
        .expect("recv snapshot");
    assert!(n_snap >= 13);
    assert_eq!(buf[0], PKT_STATE_SNAPSHOT);

    let telemetry = lobby.get_telemetry();
    assert_eq!(telemetry.active_players, 1);
    assert_eq!(telemetry.anticheat_violations, 0);

    http_handle.abort();
    udp_handle.abort();
}

#[tokio::test]
async fn e2e_lobby_coordinate_clamping_and_unit_bounds() {
    let issuer = TicketIssuer::generate_ephemeral();
    let verifier =
        TicketVerifier::from_single_public_key(issuer.key_id(), &issuer.public_key_b64())
            .expect("verifier");

    let lobby_id: u32 = 1;
    let lobby = LobbyEngine::new(lobby_id, 300, 60).with_security(PROTOCOL_VERSION, Some(verifier));
    let udp_socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("bind UDP"));
    let udp_addr = udp_socket.local_addr().expect("udp local addr");
    let udp_handle = tokio::spawn(lobby.clone().run_udp_on_socket(udp_socket));

    let client_a = UdpSocket::bind("127.0.0.1:0").await.expect("client A UDP");
    client_a.connect(udp_addr).await.expect("connect A");
    let player_a: u32 = 101;
    handshake_player(&client_a, &issuer, player_a, lobby_id).await;

    let client_b = UdpSocket::bind("127.0.0.1:0").await.expect("client B UDP");
    client_b.connect(udp_addr).await.expect("connect B");
    let player_b: u32 = 102;
    handshake_player(&client_b, &issuer, player_b, lobby_id).await;

    // 1. Out-of-bounds movement packet (5000.0, -5000.0, 3000.0) must be clamped to
    //    ([-4000.0, 4000.0] m horizontal, [-500.0, 2000.0] m vertical).
    let oob_xform = build_transform_pkt(player_a, 1, 1000, 5000.0, -5000.0, 3000.0);
    client_a
        .send(&oob_xform)
        .await
        .expect("send OOB PKT_TRANSFORM");

    // Place player B in an adjacent AOI cell so B's snapshot includes A's clamped coordinates.
    let valid_b_1 = build_transform_pkt(player_b, 1, 1000, 3950.0, -3950.0, 100.0);
    client_b
        .send(&valid_b_1)
        .await
        .expect("send valid PKT_TRANSFORM");

    let (ax, ay, az) = recv_snapshot_actor_pos(&client_b, player_a, 4000.0).await;
    assert_eq!(ax, 4000.0, "x must be clamped to +4000.0 m");
    assert_eq!(ay, -4000.0, "y must be clamped to -4000.0 m");
    assert_eq!(az, 2000.0, "z must be clamped to +2000.0 m");

    // 2. Valid meter-scale movement (1.0 m in 100 ms = 10.0 m/s) must be accepted without AC flags.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let valid_b_2 = build_transform_pkt(player_b, 2, 101_000, 3951.0, -3950.0, 100.0);
    client_b
        .send(&valid_b_2)
        .await
        .expect("send valid meter-scale PKT_TRANSFORM");

    let (bx, by, bz) = recv_snapshot_actor_pos(&client_a, player_b, 3951.0).await;
    assert!((bx - 3951.0).abs() < 1e-3);
    assert!((by - (-3950.0)).abs() < 1e-3);
    assert!((bz - 100.0).abs() < 1e-3);

    let telemetry = lobby.get_telemetry();
    assert_eq!(telemetry.active_players, 2);
    assert_eq!(telemetry.anticheat_violations, 0);

    udp_handle.abort();
}

#[test]
fn e2e_artifact_belt_equip_decay_and_bounds_safety() {
    use deadzone_server::artifact_belt::{
        ArtifactBelt, ArtifactBeltError, ArtifactKind, BeltModifiers, EquippedArtifact,
    };

    let mut belt = ArtifactBelt::<5>::new(2).expect("2 unlocked slots");
    belt.equip(0, EquippedArtifact::full(ArtifactKind::Medusa))
        .expect("equip slot 0");
    belt.equip(1, EquippedArtifact::full(ArtifactKind::Bubble))
        .expect("equip slot 1");

    // Locked slot must return typed error without panicking
    assert_eq!(
        belt.equip(2, EquippedArtifact::full(ArtifactKind::Crystal)),
        Err(ArtifactBeltError::SlotLocked {
            slot: 2,
            unlocked: 2
        })
    );

    let mods = belt.aggregate_modifiers();
    assert_eq!(mods.rad_resist_bps, 3_500);
    assert_eq!(mods.bleed_resist_bps, 1_200);
    assert_eq!(mods.rad_emission_per_sec_x100, -250);
    assert_eq!(mods.carry_weight_grams, 1_000);

    // Decay to 0 -> no passive bonuses
    belt.tick_decay(10_000);
    assert_eq!(belt.aggregate_modifiers(), BeltModifiers::ZERO);
}
