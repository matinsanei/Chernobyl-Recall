//! TDD Target Tests for Stateless Swarm Workers.
//!
//! Each test here is marked `#[ignore]` until its corresponding micro-issue is
//! implemented. A Swarm worker picks one issue, runs:
//!   `cargo test --locked --test tdd_swarm_targets <test_name> -- --ignored`
//! confirms RED, implements the scoped 1-2 file change, removes `#[ignore]`,
//! and verifies `cargo test --locked` is GREEN.

use std::time::{Duration, Instant};

use deadzone_server::anticheat::PlayerAcState;
use deadzone_server::lobby::LobbyEngine;

/// TDD Target (Issue #25):
/// C++ Dedicated-Server allows `maxSpeedCmPerSec = 1800.0f` (18.0 m/s).
/// Rust `anticheat.rs` currently caps at `14.5` m/s, causing false SPEEDHACK
/// flags for legitimate sprint+jump+slope movement at 17.5 m/s.
#[test]
#[ignore = "TDD target: align MAX_HORIZONTAL_SPEED_MPS to 18.0 m/s (1800 cm/s)"]
fn tdd_issue25_unit_parity_sprint_jump_speed_no_false_speedhack() {
    let mut ac = PlayerAcState::default();
    let t0 = Instant::now();
    assert!(ac.validate_movement(0.0, 0.0, 0.0, t0));

    // 17.5 m/s over 100ms = 1.75m (valid under C++ maxSpeedCmPerSec = 1800.0f)
    let t1 = t0 + Duration::from_millis(100);
    assert!(
        ac.validate_movement(1.75, 0.0, 0.0, t1),
        "17.5 m/s (1750 cm/s) must be accepted to match C++ Dedicated-Server"
    );
    assert_eq!(ac.speed_violations, 0);
}

/// TDD Target (Issue #23):
/// Verify 300-player LobbyEngine telemetry & tick latency stay within 60 Hz budget
/// once hot-path HashMap clones are replaced with flat buffers.
#[tokio::test]
#[ignore = "TDD target: zero-alloc flat slot & lag-comp ring buffer (Issue #23)"]
async fn tdd_issue23_lobby_300_player_p99_tick_budget() {
    let lobby = LobbyEngine::new(99, 300, 60);
    let t = lobby.get_telemetry();
    assert_eq!(t.max_players, 300);
    assert!(
        t.p99_tick_us < 4_000,
        "expected p99 tick < 4000us, got {}us",
        t.p99_tick_us
    );
}
