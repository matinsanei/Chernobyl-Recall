//! Authoritative zero-allocation extraction / exfil zone state machine.
//!
//! Coordinates are in **meters** (matching `Control-Plane` world space; UE5
//! centimeters are converted at the network boundary).

/// Lifecycle state of an authoritative extraction zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtractionState {
    /// Zone is not yet active (waiting for match phase or trigger).
    Dormant,
    /// Zone is open and awaiting uncontested occupants.
    Open,
    /// At least one occupant is inside and uncontested; hold timer is advancing.
    Extracting,
    /// Hold timer completed; occupants have successfully extracted.
    Departed,
    /// Extraction window expired or zone was explicitly cancelled.
    Cancelled,
}

/// Cylindrical world-space bounds for an extraction zone in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtractionZoneBounds {
    pub center_x_m: f32,
    pub center_y_m: f32,
    pub center_z_m: f32,
    pub radius_m: f32,
    pub half_height_m: f32,
}

impl ExtractionZoneBounds {
    /// Creates new cylindrical extraction bounds in meter-scale world coordinates.
    pub const fn new(
        center_x_m: f32,
        center_y_m: f32,
        center_z_m: f32,
        radius_m: f32,
        half_height_m: f32,
    ) -> Self {
        Self {
            center_x_m,
            center_y_m,
            center_z_m,
            radius_m,
            half_height_m,
        }
    }

    /// Returns `true` if `(x_m, y_m, z_m)` is finite and inside the cylinder.
    /// Rejects `NaN`, infinite coordinates, or invalid/non-finite zone bounds.
    pub fn is_inside(&self, x_m: f32, y_m: f32, z_m: f32) -> bool {
        if !x_m.is_finite()
            || !y_m.is_finite()
            || !z_m.is_finite()
            || !self.center_x_m.is_finite()
            || !self.center_y_m.is_finite()
            || !self.center_z_m.is_finite()
            || !self.radius_m.is_finite()
            || !self.half_height_m.is_finite()
        {
            return false;
        }
        if self.radius_m <= 0.0 || self.half_height_m < 0.0 {
            return false;
        }

        let dx = f64::from(x_m) - f64::from(self.center_x_m);
        let dy = f64::from(y_m) - f64::from(self.center_y_m);
        let dz = (f64::from(z_m) - f64::from(self.center_z_m)).abs();
        let r = f64::from(self.radius_m);
        let h = f64::from(self.half_height_m);

        dz <= h && (dx * dx + dy * dy) <= (r * r)
    }
}

/// Deterministic millisecond timing and decay configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtractionConfig {
    /// Required uncontested hold duration in milliseconds to reach `Departed`.
    pub required_hold_ms: u32,
    /// Optional total open window duration in milliseconds before `Cancelled`.
    pub window_duration_ms: Option<u32>,
    /// Percentage (0..=100) of `dt_ms` applied as hold decay while contested.
    /// `0` pauses progress; `100` decays at 1x real-time.
    pub contest_decay_pct: u8,
    /// Percentage (0..=100) of `dt_ms` applied as hold decay when unoccupied.
    pub empty_decay_pct: u8,
}

impl Default for ExtractionConfig {
    fn default() -> Self {
        Self {
            required_hold_ms: 10_000,
            window_duration_ms: None,
            contest_decay_pct: 0,
            empty_decay_pct: 100,
        }
    }
}

/// Zero-allocation, `Copy` authoritative extraction zone state machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtractionZoneFsm {
    bounds: ExtractionZoneBounds,
    config: ExtractionConfig,
    state: ExtractionState,
    hold_progress_ms: u32,
    decay_remainder_hundredths: u8,
    open_elapsed_ms: u32,
    contested: bool,
}

impl ExtractionZoneFsm {
    /// Constructs a new `Dormant` extraction zone FSM.
    pub const fn new(bounds: ExtractionZoneBounds, config: ExtractionConfig) -> Self {
        Self {
            bounds,
            config,
            state: ExtractionState::Dormant,
            hold_progress_ms: 0,
            decay_remainder_hundredths: 0,
            open_elapsed_ms: 0,
            contested: false,
        }
    }

    pub const fn bounds(&self) -> ExtractionZoneBounds {
        self.bounds
    }

    pub const fn config(&self) -> ExtractionConfig {
        self.config
    }

    pub const fn state(&self) -> ExtractionState {
        self.state
    }

    pub const fn hold_progress_ms(&self) -> u32 {
        self.hold_progress_ms
    }

    pub const fn open_elapsed_ms(&self) -> u32 {
        self.open_elapsed_ms
    }

    pub const fn is_contested(&self) -> bool {
        self.contested
    }

    /// Delegates spatial containment check to `bounds.is_inside`.
    pub fn is_inside(&self, x_m: f32, y_m: f32, z_m: f32) -> bool {
        self.bounds.is_inside(x_m, y_m, z_m)
    }

    /// Returns normalized hold progress in `[0.0, 1.0]`.
    pub fn progress_fraction(&self) -> f32 {
        if self.state == ExtractionState::Departed {
            return 1.0;
        }
        if self.config.required_hold_ms == 0 {
            return 0.0;
        }
        (self.hold_progress_ms as f32 / self.config.required_hold_ms as f32).clamp(0.0, 1.0)
    }

    /// Transitions `Dormant -> Open`. Returns `true` if transitioned.
    pub fn activate(&mut self) -> bool {
        if self.state == ExtractionState::Dormant {
            self.state = ExtractionState::Open;
            true
        } else {
            false
        }
    }

    /// Transitions active states (`Dormant | Open | Extracting`) to `Cancelled`.
    /// Returns `false` if already in a terminal state (`Departed` or `Cancelled`).
    pub fn cancel(&mut self) -> bool {
        match self.state {
            ExtractionState::Dormant | ExtractionState::Open | ExtractionState::Extracting => {
                self.state = ExtractionState::Cancelled;
                self.hold_progress_ms = 0;
                self.decay_remainder_hundredths = 0;
                self.contested = false;
                true
            }
            ExtractionState::Departed | ExtractionState::Cancelled => false,
        }
    }

    /// Resets the FSM back to `Dormant` with zeroed timers.
    pub fn reset(&mut self) {
        self.state = ExtractionState::Dormant;
        self.hold_progress_ms = 0;
        self.decay_remainder_hundredths = 0;
        self.open_elapsed_ms = 0;
        self.contested = false;
    }

    /// Resets timers and transitions directly to `Open`.
    pub fn reopen(&mut self) {
        self.state = ExtractionState::Open;
        self.hold_progress_ms = 0;
        self.decay_remainder_hundredths = 0;
        self.open_elapsed_ms = 0;
        self.contested = false;
    }

    fn apply_decay(&mut self, effective_dt: u32, decay_pct: u8) {
        if self.hold_progress_ms == 0 {
            self.decay_remainder_hundredths = 0;
            return;
        }
        if decay_pct == 0 {
            return;
        }
        let pct = u64::from(decay_pct.min(100));
        let total_hundredths =
            u64::from(self.decay_remainder_hundredths) + u64::from(effective_dt) * pct;
        let decay = (total_hundredths / 100) as u32;
        let rem = (total_hundredths % 100) as u8;
        self.hold_progress_ms = self.hold_progress_ms.saturating_sub(decay);
        self.decay_remainder_hundredths = if self.hold_progress_ms == 0 { 0 } else { rem };
    }

    /// Advances the FSM deterministically by `dt_ms` milliseconds.
    pub fn step_ms(
        &mut self,
        dt_ms: u32,
        occupants_inside: u32,
        contested: bool,
    ) -> ExtractionState {
        if matches!(
            self.state,
            ExtractionState::Dormant | ExtractionState::Departed | ExtractionState::Cancelled
        ) {
            return self.state;
        }

        let (effective_dt, expired) = match self.config.window_duration_ms {
            Some(limit) => {
                let remaining = limit.saturating_sub(self.open_elapsed_ms);
                self.open_elapsed_ms = self.open_elapsed_ms.saturating_add(dt_ms).min(limit);
                (dt_ms.min(remaining), self.open_elapsed_ms >= limit)
            }
            None => (dt_ms, false),
        };

        if occupants_inside > 0 && !contested {
            self.contested = false;
            self.decay_remainder_hundredths = 0;
            self.hold_progress_ms = self
                .hold_progress_ms
                .saturating_add(effective_dt)
                .min(self.config.required_hold_ms);

            if self.hold_progress_ms >= self.config.required_hold_ms {
                self.state = ExtractionState::Departed;
                return self.state;
            }
            self.state = ExtractionState::Extracting;
        } else if contested {
            self.contested = true;
            self.apply_decay(effective_dt, self.config.contest_decay_pct);
            if self.hold_progress_ms == 0 {
                self.state = ExtractionState::Open;
            }
        } else {
            self.contested = false;
            self.apply_decay(effective_dt, self.config.empty_decay_pct);
            self.state = ExtractionState::Open;
        }

        if expired {
            self.state = ExtractionState::Cancelled;
            self.hold_progress_ms = 0;
            self.decay_remainder_hundredths = 0;
            self.contested = false;
        }

        self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_copy<T: Copy>() {}

    fn sample_bounds() -> ExtractionZoneBounds {
        ExtractionZoneBounds::new(100.0, -50.0, 10.0, 15.0, 4.0)
    }

    fn sample_fsm(config: ExtractionConfig) -> ExtractionZoneFsm {
        ExtractionZoneFsm::new(sample_bounds(), config)
    }

    #[test]
    fn extraction_zone_types_are_copy_zero_alloc() {
        assert_copy::<ExtractionState>();
        assert_copy::<ExtractionZoneBounds>();
        assert_copy::<ExtractionConfig>();
        assert_copy::<ExtractionZoneFsm>();
        // Stack-only copy semantics check
        let a = sample_fsm(ExtractionConfig::default());
        let b = a;
        assert_eq!(a, b);
    }

    #[test]
    fn containment_accepts_center_and_exact_boundary() {
        let fsm = sample_fsm(ExtractionConfig::default());
        // Center
        assert!(fsm.is_inside(100.0, -50.0, 10.0));
        // Exact horizontal radius boundary (15.0m along +X) and Z boundary (+4.0m / -4.0m)
        assert!(fsm.is_inside(115.0, -50.0, 14.0));
        assert!(fsm.is_inside(100.0, -35.0, 6.0));
        // Just outside horizontal radius
        assert!(!fsm.is_inside(115.01, -50.0, 10.0));
        // Just outside vertical half-height
        assert!(!fsm.is_inside(100.0, -50.0, 14.01));
        assert!(!fsm.is_inside(100.0, -50.0, 5.99));
    }

    #[test]
    fn containment_rejects_nan_and_infinite_coordinates() {
        let fsm = sample_fsm(ExtractionConfig::default());
        assert!(!fsm.is_inside(f32::NAN, -50.0, 10.0));
        assert!(!fsm.is_inside(100.0, f32::NAN, 10.0));
        assert!(!fsm.is_inside(100.0, -50.0, f32::NAN));
        assert!(!fsm.is_inside(f32::INFINITY, -50.0, 10.0));
        assert!(!fsm.is_inside(100.0, f32::NEG_INFINITY, 10.0));
        assert!(!fsm.is_inside(100.0, -50.0, f32::INFINITY));

        // Invalid bounds also reject
        let nan_bounds = ExtractionZoneBounds::new(f32::NAN, 0.0, 0.0, 10.0, 5.0);
        assert!(!nan_bounds.is_inside(0.0, 0.0, 0.0));
        let zero_radius = ExtractionZoneBounds::new(0.0, 0.0, 0.0, 0.0, 5.0);
        assert!(!zero_radius.is_inside(0.0, 0.0, 0.0));
        let neg_height = ExtractionZoneBounds::new(0.0, 0.0, 0.0, 10.0, -1.0);
        assert!(!neg_height.is_inside(0.0, 0.0, 0.0));
    }

    #[test]
    fn dormant_ignores_step_until_activated() {
        let mut fsm = sample_fsm(ExtractionConfig::default());
        assert_eq!(fsm.state(), ExtractionState::Dormant);
        assert_eq!(fsm.step_ms(5_000, 2, false), ExtractionState::Dormant);
        assert_eq!(fsm.hold_progress_ms(), 0);
        assert_eq!(fsm.open_elapsed_ms(), 0);

        assert!(fsm.activate());
        assert_eq!(fsm.state(), ExtractionState::Open);
        // Second activate is a no-op
        assert!(!fsm.activate());
    }

    #[test]
    fn uncontested_extraction_completes_deterministically() {
        let mut fsm = sample_fsm(ExtractionConfig {
            required_hold_ms: 10_000,
            ..Default::default()
        });
        assert!(fsm.activate());

        assert_eq!(fsm.step_ms(4_000, 1, false), ExtractionState::Extracting);
        assert_eq!(fsm.hold_progress_ms(), 4_000);
        assert!((fsm.progress_fraction() - 0.4).abs() < 1e-6);

        assert_eq!(fsm.step_ms(5_999, 2, false), ExtractionState::Extracting);
        assert_eq!(fsm.hold_progress_ms(), 9_999);

        // Final 1ms completes extraction; extra dt is clamped
        assert_eq!(fsm.step_ms(500, 1, false), ExtractionState::Departed);
        assert_eq!(fsm.hold_progress_ms(), 10_000);
        assert!((fsm.progress_fraction() - 1.0).abs() < 1e-6);

        // Terminal Departed state does not regress even if contested or empty
        assert_eq!(fsm.step_ms(5_000, 0, true), ExtractionState::Departed);
        assert!(!fsm.cancel());
    }

    #[test]
    fn contestation_pauses_or_decays_progress() {
        // Pause mode (contest_decay_pct = 0)
        let mut paused = sample_fsm(ExtractionConfig {
            required_hold_ms: 10_000,
            contest_decay_pct: 0,
            ..Default::default()
        });
        paused.activate();
        assert_eq!(paused.step_ms(5_000, 1, false), ExtractionState::Extracting);
        assert_eq!(paused.step_ms(3_000, 1, true), ExtractionState::Extracting);
        assert!(paused.is_contested());
        assert_eq!(paused.hold_progress_ms(), 5_000);

        // Uncontested resumes from 5_000ms
        assert_eq!(paused.step_ms(5_000, 1, false), ExtractionState::Departed);
        assert!(!paused.is_contested());

        // Decay mode (contest_decay_pct = 50)
        let mut decaying = sample_fsm(ExtractionConfig {
            required_hold_ms: 10_000,
            contest_decay_pct: 50,
            ..Default::default()
        });
        decaying.activate();
        decaying.step_ms(4_000, 1, false);
        assert_eq!(
            decaying.step_ms(4_000, 1, true),
            ExtractionState::Extracting
        );
        assert_eq!(decaying.hold_progress_ms(), 2_000);
        // Decaying all the way to 0 reverts state to Open
        assert_eq!(decaying.step_ms(4_000, 1, true), ExtractionState::Open);
        assert_eq!(decaying.hold_progress_ms(), 0);
    }

    #[test]
    fn empty_zone_decays_and_returns_to_open() {
        let mut fsm = sample_fsm(ExtractionConfig {
            required_hold_ms: 10_000,
            empty_decay_pct: 100,
            ..Default::default()
        });
        fsm.activate();
        fsm.step_ms(4_000, 1, false);
        assert_eq!(fsm.state(), ExtractionState::Extracting);

        // Occupants step out for 1_500ms -> drops to 2_500ms and Open
        assert_eq!(fsm.step_ms(1_500, 0, false), ExtractionState::Open);
        assert_eq!(fsm.hold_progress_ms(), 2_500);

        // Occupants step out for another 3_000ms -> clamped to 0
        assert_eq!(fsm.step_ms(3_000, 0, false), ExtractionState::Open);
        assert_eq!(fsm.hold_progress_ms(), 0);
    }

    #[test]
    fn window_expiry_cancels_unless_departed_in_time() {
        let mut expired = sample_fsm(ExtractionConfig {
            required_hold_ms: 10_000,
            window_duration_ms: Some(12_000),
            ..Default::default()
        });
        expired.activate();
        expired.step_ms(5_000, 0, false);
        // Only 7_000ms left in window, cannot complete 10_000ms hold
        assert_eq!(expired.step_ms(8_000, 1, false), ExtractionState::Cancelled);
        assert_eq!(expired.hold_progress_ms(), 0);
        assert_eq!(expired.open_elapsed_ms(), 12_000);

        // Completing right at the window boundary succeeds as Departed
        let mut clutch = sample_fsm(ExtractionConfig {
            required_hold_ms: 10_000,
            window_duration_ms: Some(12_000),
            ..Default::default()
        });
        clutch.activate();
        clutch.step_ms(2_000, 0, false);
        assert_eq!(clutch.step_ms(10_000, 1, false), ExtractionState::Departed);
    }

    #[test]
    fn reset_and_reopen_clear_state_cleanly() {
        let mut fsm = sample_fsm(ExtractionConfig::default());
        fsm.activate();
        fsm.step_ms(6_000, 1, false);
        assert!(fsm.cancel());
        assert_eq!(fsm.state(), ExtractionState::Cancelled);

        fsm.reopen();
        assert_eq!(fsm.state(), ExtractionState::Open);
        assert_eq!(fsm.hold_progress_ms(), 0);
        assert_eq!(fsm.open_elapsed_ms(), 0);
        assert!(!fsm.is_contested());

        fsm.step_ms(3_000, 1, false);
        fsm.reset();
        assert_eq!(fsm.state(), ExtractionState::Dormant);
        assert_eq!(fsm.hold_progress_ms(), 0);
        assert_eq!(fsm.open_elapsed_ms(), 0);
        assert!(!fsm.is_contested());
    }

    #[test]
    fn empty_fractional_decay_accumulates_across_short_ticks() {
        let cfg = ExtractionConfig {
            required_hold_ms: 10_000,
            empty_decay_pct: 1,
            ..Default::default()
        };

        let mut short_ticks = sample_fsm(cfg);
        short_ticks.activate();
        short_ticks.step_ms(5_000, 1, false);
        for _ in 0..100 {
            short_ticks.step_ms(16, 0, false);
        }

        let mut single_tick = sample_fsm(cfg);
        single_tick.activate();
        single_tick.step_ms(5_000, 1, false);
        single_tick.step_ms(1_600, 0, false);

        assert_eq!(short_ticks.hold_progress_ms(), 4_984);
        assert_eq!(
            short_ticks.hold_progress_ms(),
            single_tick.hold_progress_ms()
        );
    }

    #[test]
    fn contested_fractional_decay_accumulates_across_short_ticks() {
        let cfg = ExtractionConfig {
            required_hold_ms: 10_000,
            contest_decay_pct: 1,
            ..Default::default()
        };

        let mut short_ticks = sample_fsm(cfg);
        short_ticks.activate();
        short_ticks.step_ms(5_000, 1, false);
        for _ in 0..100 {
            short_ticks.step_ms(16, 1, true);
        }

        let mut single_tick = sample_fsm(cfg);
        single_tick.activate();
        single_tick.step_ms(5_000, 1, false);
        single_tick.step_ms(1_600, 1, true);

        assert_eq!(short_ticks.hold_progress_ms(), 4_984);
        assert_eq!(
            short_ticks.hold_progress_ms(),
            single_tick.hold_progress_ms()
        );
    }

    #[test]
    fn reset_and_reopen_clear_fractional_decay_state() {
        let cfg = ExtractionConfig {
            required_hold_ms: 10_000,
            empty_decay_pct: 1,
            ..Default::default()
        };

        let mut fsm = sample_fsm(cfg);
        fsm.activate();
        fsm.step_ms(1_000, 1, false);
        // Accumulate 90 hundredths (0.9ms) of fractional decay without crossing 1ms
        fsm.step_ms(90, 0, false);
        assert_eq!(fsm.hold_progress_ms(), 1_000);

        fsm.reopen();
        fsm.step_ms(1_000, 1, false);
        // Another 20 hundredths (0.2ms) must NOT combine with pre-reopen 90 hundredths
        fsm.step_ms(20, 0, false);
        assert_eq!(fsm.hold_progress_ms(), 1_000);

        // Repeat for reset()
        fsm.step_ms(90, 0, false);
        fsm.reset();
        fsm.activate();
        fsm.step_ms(1_000, 1, false);
        fsm.step_ms(20, 0, false);
        assert_eq!(fsm.hold_progress_ms(), 1_000);
    }
}
