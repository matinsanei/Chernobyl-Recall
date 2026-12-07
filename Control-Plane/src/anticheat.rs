use std::collections::HashMap;
use std::time::Instant;

/// Maximum legitimate horizontal sprint + jump + slope tolerance in m/s.
const MAX_HORIZONTAL_SPEED_MPS: f32 = 14.5;
/// Minimum legitimate time between shots in milliseconds per weapon_id.
pub fn min_shot_interval_ms(weapon_id: u16) -> u64 {
    match weapon_id {
        1 => 75,  // AK-74M (~800 RPM cap)
        2 => 90,  // VSS Vintorez
        3 => 250, // SVD-M sniper
        _ => 70,
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlayerAcState {
    pub last_pos: Option<(f32, f32, f32, Instant)>,
    pub last_shot_at: Option<Instant>,
    pub speed_violations: u32,
    pub firerate_violations: u32,
    pub flagged: bool,
}

impl PlayerAcState {
    /// Validates horizontal movement displacement against elapsed time.
    /// Returns true if valid, false if teleport/speedhack detected.
    pub fn validate_movement(&mut self, x: f32, y: f32, z: f32, now: Instant) -> bool {
        if let Some((px, py, _pz, prev_t)) = self.last_pos {
            let dt = now.duration_since(prev_t).as_secs_f32();
            if dt >= 0.005 {
                let dx = x - px;
                let dy = y - py;
                let dist = (dx * dx + dy * dy).sqrt();
                let speed = dist / dt;
                // Allow initial spawn/respawn grace if dt > 2.0s or small step <= 1.2m
                if dt < 2.0 && dist > 1.2 && speed > MAX_HORIZONTAL_SPEED_MPS {
                    self.speed_violations = self.speed_violations.saturating_add(1);
                    if self.total_violations() >= 10 {
                        self.flagged = true;
                    }
                    return false;
                }
            }
        }
        self.last_pos = Some((x, y, z, now));
        true
    }

    /// Validates weapon fire rate against minimum per-weapon cooldown.
    /// Returns true if allowed, false if rapid-fire cheat detected.
    pub fn validate_fire_rate(&mut self, weapon_id: u16, now: Instant) -> bool {
        let min_ms = min_shot_interval_ms(weapon_id);
        if let Some(prev) = self.last_shot_at {
            let elapsed_ms = now.duration_since(prev).as_millis() as u64;
            if elapsed_ms < min_ms {
                self.firerate_violations = self.firerate_violations.saturating_add(1);
                if self.total_violations() >= 10 {
                    self.flagged = true;
                }
                return false;
            }
        }
        self.last_shot_at = Some(now);
        true
    }

    pub fn total_violations(&self) -> u32 {
        self.speed_violations + self.firerate_violations
    }
}

#[derive(Default)]
pub struct AntiCheatMonitor {
    pub players: HashMap<u32, PlayerAcState>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_speedhack_detection() {
        let mut ac = PlayerAcState::default();
        let t0 = Instant::now();
        assert!(ac.validate_movement(0.0, 0.0, 10.0, t0));
        // Normal sprint: 0.3m in 33ms (~9 m/s) -> OK
        let t1 = t0 + Duration::from_millis(33);
        assert!(ac.validate_movement(0.3, 0.0, 10.0, t1));
        // Teleport/speedhack: 50m in 33ms (~1500 m/s) -> REJECTED
        let t2 = t1 + Duration::from_millis(33);
        assert!(!ac.validate_movement(50.3, 0.0, 10.0, t2));
        assert_eq!(ac.speed_violations, 1);
    }

    #[test]
    fn test_rapid_fire_detection() {
        let mut ac = PlayerAcState::default();
        let t0 = Instant::now();
        assert!(ac.validate_fire_rate(1, t0));
        // 10ms later for AK-74M (min 75ms) -> REJECTED
        assert!(!ac.validate_fire_rate(1, t0 + Duration::from_millis(10)));
        assert_eq!(ac.firerate_violations, 1);
        // 80ms later -> OK
        assert!(ac.validate_fire_rate(1, t0 + Duration::from_millis(80)));
    }
}
