//! Deterministic, zero-allocation meter-scale storm zone state machine.
//!
//! Coordinates and radii are in meters (`_m`), matching the UE5/Dedicated-Server
//! 200,000 cm (`2,000.0 m`) initial safe zone and multi-phase shrink schedule.

use std::f32::consts::TAU;

/// Initial safe-zone radius in meters (matches Dedicated-Server 200,000 cm).
pub const INITIAL_STORM_RADIUS_M: f32 = 2_000.0;

/// Configuration for a single storm phase (all distances in meters, durations in seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StormPhaseConfig {
    pub phase_index: u8,
    pub wait_secs: f32,
    pub shrink_secs: f32,
    pub target_radius_m: f32,
    pub damage_per_sec: f32,
    pub max_center_offset_m: f32,
}

/// Default 6-phase storm schedule in meters.
pub const DEFAULT_STORM_PHASES: [StormPhaseConfig; 6] = [
    StormPhaseConfig {
        phase_index: 0,
        wait_secs: 30.0,
        shrink_secs: 45.0,
        target_radius_m: 1_000.0,
        damage_per_sec: 5.0,
        max_center_offset_m: 400.0,
    },
    StormPhaseConfig {
        phase_index: 1,
        wait_secs: 25.0,
        shrink_secs: 45.0,
        target_radius_m: 550.0,
        damage_per_sec: 8.0,
        max_center_offset_m: 225.0,
    },
    StormPhaseConfig {
        phase_index: 2,
        wait_secs: 25.0,
        shrink_secs: 45.0,
        target_radius_m: 302.5,
        damage_per_sec: 11.0,
        max_center_offset_m: 123.75,
    },
    StormPhaseConfig {
        phase_index: 3,
        wait_secs: 25.0,
        shrink_secs: 45.0,
        target_radius_m: 166.375,
        damage_per_sec: 14.0,
        max_center_offset_m: 68.0,
    },
    StormPhaseConfig {
        phase_index: 4,
        wait_secs: 25.0,
        shrink_secs: 45.0,
        target_radius_m: 91.5,
        damage_per_sec: 17.0,
        max_center_offset_m: 37.0,
    },
    StormPhaseConfig {
        phase_index: 5,
        wait_secs: 20.0,
        shrink_secs: 40.0,
        target_radius_m: 25.0,
        damage_per_sec: 20.0,
        max_center_offset_m: 20.0,
    },
];

/// Current stage within a storm phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StormStage {
    Waiting,
    Shrinking,
    Surge,
}

/// Deterministic SplitMix64 PRNG step.
#[inline]
pub fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[inline]
fn next_unit_f32(state: &mut u64) -> f32 {
    const SCALE: f32 = 1.0 / ((1u32 << 24) as f32);
    ((splitmix64(state) >> 40) as f32) * SCALE
}

#[inline]
fn sample_center_offset(state: &mut u64, max_offset_m: f32) -> (f32, f32) {
    if !max_offset_m.is_finite() || max_offset_m <= 0.0 {
        return (0.0, 0.0);
    }
    let angle = next_unit_f32(state) * TAU;
    let dist = next_unit_f32(state).sqrt() * max_offset_m;
    (dist * angle.cos(), dist * angle.sin())
}

/// Authoritative meter-scale storm zone state machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StormZoneState {
    pub seed: u64,
    pub phase_index: usize,
    pub stage: StormStage,
    pub current_center_x_m: f32,
    pub current_center_y_m: f32,
    pub current_radius_m: f32,
    pub start_center_x_m: f32,
    pub start_center_y_m: f32,
    pub start_radius_m: f32,
    pub target_center_x_m: f32,
    pub target_center_y_m: f32,
    pub target_radius_m: f32,
    pub stage_elapsed_secs: f32,
    pub stage_duration_secs: f32,
    pub damage_per_sec: f32,
}

impl StormZoneState {
    /// Creates a new storm zone initialized at `(0, 0)` with `INITIAL_STORM_RADIUS_M`.
    pub fn new(seed: u64) -> Self {
        let mut prng = seed;
        let cfg = DEFAULT_STORM_PHASES[0];
        let (dx, dy) = sample_center_offset(&mut prng, cfg.max_center_offset_m);

        Self {
            seed: prng,
            phase_index: 0,
            stage: StormStage::Waiting,
            current_center_x_m: 0.0,
            current_center_y_m: 0.0,
            current_radius_m: INITIAL_STORM_RADIUS_M,
            start_center_x_m: 0.0,
            start_center_y_m: 0.0,
            start_radius_m: INITIAL_STORM_RADIUS_M,
            target_center_x_m: dx,
            target_center_y_m: dy,
            target_radius_m: cfg.target_radius_m,
            stage_elapsed_secs: 0.0,
            stage_duration_secs: cfg.wait_secs,
            damage_per_sec: cfg.damage_per_sec,
        }
    }

    /// Advances the storm zone state machine by `dt_secs` using linear shrink interpolation.
    ///
    /// Non-finite or non-positive `dt_secs` values are ignored as no-ops.
    pub fn step(&mut self, dt_secs: f32) {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return;
        }

        let mut remaining = dt_secs;
        while remaining > 0.0 {
            match self.stage {
                StormStage::Surge => break,
                StormStage::Waiting => {
                    let time_left = (self.stage_duration_secs - self.stage_elapsed_secs).max(0.0);
                    if remaining < time_left {
                        self.stage_elapsed_secs += remaining;
                        break;
                    }
                    remaining -= time_left;
                    let cfg = DEFAULT_STORM_PHASES[self.phase_index];
                    self.stage = StormStage::Shrinking;
                    self.stage_elapsed_secs = 0.0;
                    self.stage_duration_secs = cfg.shrink_secs;
                    self.start_center_x_m = self.current_center_x_m;
                    self.start_center_y_m = self.current_center_y_m;
                    self.start_radius_m = self.current_radius_m;
                }
                StormStage::Shrinking => {
                    let time_left = (self.stage_duration_secs - self.stage_elapsed_secs).max(0.0);
                    if remaining < time_left && self.stage_duration_secs > 0.0 {
                        self.stage_elapsed_secs += remaining;
                        let t =
                            (self.stage_elapsed_secs / self.stage_duration_secs).clamp(0.0, 1.0);
                        self.current_center_x_m = self.start_center_x_m
                            + (self.target_center_x_m - self.start_center_x_m) * t;
                        self.current_center_y_m = self.start_center_y_m
                            + (self.target_center_y_m - self.start_center_y_m) * t;
                        self.current_radius_m =
                            self.start_radius_m + (self.target_radius_m - self.start_radius_m) * t;
                        break;
                    }

                    remaining -= time_left;
                    self.current_center_x_m = self.target_center_x_m;
                    self.current_center_y_m = self.target_center_y_m;
                    self.current_radius_m = self.target_radius_m;
                    self.start_center_x_m = self.target_center_x_m;
                    self.start_center_y_m = self.target_center_y_m;
                    self.start_radius_m = self.target_radius_m;

                    if self.phase_index + 1 < DEFAULT_STORM_PHASES.len() {
                        self.phase_index += 1;
                        let next_cfg = DEFAULT_STORM_PHASES[self.phase_index];
                        let (dx, dy) =
                            sample_center_offset(&mut self.seed, next_cfg.max_center_offset_m);
                        self.stage = StormStage::Waiting;
                        self.stage_elapsed_secs = 0.0;
                        self.stage_duration_secs = next_cfg.wait_secs;
                        self.target_center_x_m = self.current_center_x_m + dx;
                        self.target_center_y_m = self.current_center_y_m + dy;
                        self.target_radius_m = next_cfg.target_radius_m;
                        self.damage_per_sec = next_cfg.damage_per_sec;
                    } else {
                        self.stage = StormStage::Surge;
                        self.stage_elapsed_secs = 0.0;
                        self.stage_duration_secs = 0.0;
                        break;
                    }
                }
            }
        }
    }

    /// Returns `true` if `(x_m, y_m)` is outside the current safe zone (or non-finite).
    #[inline]
    pub fn is_outside_zone(&self, x_m: f32, y_m: f32) -> bool {
        if !x_m.is_finite()
            || !y_m.is_finite()
            || !self.current_center_x_m.is_finite()
            || !self.current_center_y_m.is_finite()
            || !self.current_radius_m.is_finite()
            || self.current_radius_m < 0.0
        {
            return true;
        }
        let dx = f64::from(x_m) - f64::from(self.current_center_x_m);
        let dy = f64::from(y_m) - f64::from(self.current_center_y_m);
        let r = f64::from(self.current_radius_m);
        (dx * dx + dy * dy) > (r * r)
    }

    /// Computes finite, non-negative storm damage for `(x_m, y_m)` over `dt_secs`.
    ///
    /// Returns `0.0` when inside the safe zone, when any coordinate or `dt_secs` is non-finite,
    /// or when `dt_secs` is non-positive, preventing `NaN` propagation into player health.
    #[inline]
    pub fn damage_for_tick(&self, x_m: f32, y_m: f32, dt_secs: f32) -> f32 {
        if !dt_secs.is_finite()
            || dt_secs <= 0.0
            || !x_m.is_finite()
            || !y_m.is_finite()
            || !self.damage_per_sec.is_finite()
            || self.damage_per_sec <= 0.0
        {
            return 0.0;
        }
        if self.is_outside_zone(x_m, y_m) {
            let dmg = self.damage_per_sec * dt_secs;
            if dmg.is_finite() {
                dmg.max(0.0)
            } else {
                0.0
            }
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_seed_parity() {
        let mut a = StormZoneState::new(0xDEAD_BEEF_CAFE_BABE);
        let mut b = StormZoneState::new(0xDEAD_BEEF_CAFE_BABE);
        let c = StormZoneState::new(0x1234_5678_9ABC_DEF0);

        assert_eq!(a, b);
        assert_ne!(
            (a.target_center_x_m, a.target_center_y_m),
            (c.target_center_x_m, c.target_center_y_m)
        );

        for _ in 0..120 {
            a.step(0.5);
            b.step(0.5);
        }
        assert_eq!(a, b);
    }

    #[test]
    fn shrink_interpolation_bounds_and_midpoint() {
        let mut zone = StormZoneState::new(42);
        let cfg0 = DEFAULT_STORM_PHASES[0];

        // Advance past Waiting into Shrinking
        zone.step(cfg0.wait_secs);
        assert_eq!(zone.stage, StormStage::Shrinking);
        assert!((zone.current_radius_m - INITIAL_STORM_RADIUS_M).abs() < 1e-4);

        // Midpoint of Shrinking
        zone.step(cfg0.shrink_secs * 0.5);
        let expected_mid_r =
            INITIAL_STORM_RADIUS_M + (cfg0.target_radius_m - INITIAL_STORM_RADIUS_M) * 0.5;
        assert!(
            (zone.current_radius_m - expected_mid_r).abs() < 1e-3,
            "expected mid radius {expected_mid_r}, got {}",
            zone.current_radius_m
        );
        let expected_mid_x = zone.target_center_x_m * 0.5;
        let expected_mid_y = zone.target_center_y_m * 0.5;
        assert!((zone.current_center_x_m - expected_mid_x).abs() < 1e-3);
        assert!((zone.current_center_y_m - expected_mid_y).abs() < 1e-3);

        // Finish Shrinking -> advances to Phase 1 Waiting
        zone.step(cfg0.shrink_secs * 0.5);
        assert_eq!(zone.phase_index, 1);
        assert_eq!(zone.stage, StormStage::Waiting);
        assert!((zone.current_radius_m - cfg0.target_radius_m).abs() < 1e-4);
    }

    #[test]
    fn inside_outside_boundary_and_damage() {
        let zone = StormZoneState::new(7);
        // Center is (0, 0), radius is 2000.0 m
        assert!(!zone.is_outside_zone(0.0, 0.0));
        assert!(!zone.is_outside_zone(2000.0, 0.0)); // on boundary = inside
        assert!(zone.is_outside_zone(2000.01, 0.0));

        assert_eq!(zone.damage_for_tick(0.0, 0.0, 1.0), 0.0);
        assert_eq!(zone.damage_for_tick(2000.0, 0.0, 1.0), 0.0);
        assert!((zone.damage_for_tick(2500.0, 0.0, 0.5) - 2.5).abs() < 1e-6);
        assert_eq!(zone.damage_for_tick(-2500.0, 0.0, 1.0), 5.0);
    }

    #[test]
    fn non_finite_coordinate_and_dt_safety() {
        let mut zone = StormZoneState::new(99);
        let before = zone;

        // Non-finite or non-positive dt must be a no-op
        zone.step(f32::NAN);
        zone.step(f32::INFINITY);
        zone.step(-5.0);
        assert_eq!(zone, before);

        // Non-finite coordinates fail closed for outside check, and return 0.0 damage
        assert!(zone.is_outside_zone(f32::NAN, 0.0));
        assert!(zone.is_outside_zone(0.0, f32::INFINITY));
        assert!(zone.is_outside_zone(f32::NEG_INFINITY, 0.0));

        assert_eq!(zone.damage_for_tick(f32::NAN, 0.0, 1.0), 0.0);
        assert_eq!(zone.damage_for_tick(0.0, f32::INFINITY, 1.0), 0.0);
        assert_eq!(zone.damage_for_tick(5000.0, 0.0, f32::NAN), 0.0);
        assert_eq!(zone.damage_for_tick(5000.0, 0.0, f32::INFINITY), 0.0);
        assert_eq!(zone.damage_for_tick(5000.0, 0.0, -1.0), 0.0);
    }

    #[test]
    fn phase_progression_reaches_surge() {
        let mut zone = StormZoneState::new(12345);
        for _ in 0..1000 {
            zone.step(1.0);
        }
        assert_eq!(zone.stage, StormStage::Surge);
        assert_eq!(zone.phase_index, DEFAULT_STORM_PHASES.len() - 1);
        assert!(
            (zone.current_radius_m
                - DEFAULT_STORM_PHASES[DEFAULT_STORM_PHASES.len() - 1].target_radius_m)
                .abs()
                < 1e-4
        );
        assert!((zone.damage_per_sec - 20.0).abs() < 1e-6);
    }

    #[test]
    fn single_large_dt_matches_stepped_progression() {
        let mut stepped = StormZoneState::new(777);
        let mut jumped = StormZoneState::new(777);

        for _ in 0..500 {
            stepped.step(1.0);
        }
        jumped.step(500.0);

        assert_eq!(stepped.phase_index, jumped.phase_index);
        assert_eq!(stepped.stage, jumped.stage);
        assert!((stepped.current_radius_m - jumped.current_radius_m).abs() < 1e-4);
        assert!((stepped.current_center_x_m - jumped.current_center_x_m).abs() < 1e-4);
        assert!((stepped.current_center_y_m - jumped.current_center_y_m).abs() < 1e-4);
    }
}
