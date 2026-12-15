//! Deterministic, zero-allocation radiation exposure and antirad decay FSM.
//!
//! Designed for authoritative 60Hz parity between `LobbyEngine` and UE5 `Client-Mod`.

/// Discrete radiation severity tiers derived from accumulated dose (mSv).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum RadiationTier {
    #[default]
    Clear,
    Mild,
    Severe,
    Lethal,
}

/// Configuration parameters for the deterministic radiation dosimeter FSM.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DosimeterConfig {
    pub max_dose_msv: f64,
    pub mild_threshold_msv: f64,
    pub severe_threshold_msv: f64,
    pub lethal_threshold_msv: f64,
    pub natural_decay_msv_per_sec: f64,
    pub mild_damage_per_sec: f64,
    pub severe_damage_per_sec: f64,
    pub lethal_damage_per_sec: f64,
}

impl Default for DosimeterConfig {
    fn default() -> Self {
        Self {
            max_dose_msv: 1000.0,
            mild_threshold_msv: 100.0,
            severe_threshold_msv: 400.0,
            lethal_threshold_msv: 800.0,
            natural_decay_msv_per_sec: 1.5,
            mild_damage_per_sec: 1.0,
            severe_damage_per_sec: 4.5,
            lethal_damage_per_sec: 12.0,
        }
    }
}

/// Zero-allocation deterministic state for a player's radiation dosimeter.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DosimeterState {
    dose_msv: f64,
}

impl DosimeterState {
    /// Creates a new dosimeter state at `0.0` mSv.
    pub const fn new() -> Self {
        Self { dose_msv: 0.0 }
    }

    /// Returns the current accumulated radiation dose in mSv.
    pub const fn dose_msv(&self) -> f64 {
        self.dose_msv
    }

    /// Applies radiation exposure over `dt_ms` milliseconds using `f64` intermediates.
    ///
    /// Clamps the resulting dose to `[0.0, config.max_dose_msv]` and safely ignores
    /// non-finite/negative inputs or `dt_ms == 0`.
    pub fn apply_exposure(
        &mut self,
        config: &DosimeterConfig,
        intensity_msv_per_sec: f64,
        dt_ms: u32,
    ) {
        if dt_ms == 0 || !is_positive_finite(intensity_msv_per_sec) {
            return;
        }
        if !config.max_dose_msv.is_finite() {
            return;
        }
        if config.max_dose_msv <= 0.0 {
            self.dose_msv = 0.0;
            return;
        }

        let dt_sec = f64::from(dt_ms) / 1000.0;
        let delta = intensity_msv_per_sec * dt_sec;
        if !is_positive_finite(delta) {
            return;
        }

        self.dose_msv = (self.dose_msv + delta).clamp(0.0, config.max_dose_msv);
    }

    /// Applies an immediate antirad dose reduction in mSv, clamped to `>= 0.0`.
    ///
    /// Safely ignores non-finite or non-positive inputs.
    pub fn apply_antirad(&mut self, dose_reduction_msv: f64) {
        if !is_positive_finite(dose_reduction_msv) {
            return;
        }
        self.dose_msv = (self.dose_msv - dose_reduction_msv).max(0.0);
    }

    /// Advances natural/antirad decay toward `0.0` over `dt_ms` milliseconds.
    ///
    /// Safely ignores `dt_ms == 0` or non-finite/non-positive decay rates.
    pub fn step_decay(&mut self, config: &DosimeterConfig, dt_ms: u32) {
        if dt_ms == 0 || !is_positive_finite(config.natural_decay_msv_per_sec) {
            return;
        }

        let dt_sec = f64::from(dt_ms) / 1000.0;
        let decay = config.natural_decay_msv_per_sec * dt_sec;
        if !is_positive_finite(decay) {
            return;
        }

        self.dose_msv = (self.dose_msv - decay).max(0.0);
    }

    /// Returns the current severity tier based on accumulated dose and thresholds.
    pub fn severity_tier(&self, config: &DosimeterConfig) -> RadiationTier {
        if config.lethal_threshold_msv.is_finite() && self.dose_msv >= config.lethal_threshold_msv {
            RadiationTier::Lethal
        } else if config.severe_threshold_msv.is_finite()
            && self.dose_msv >= config.severe_threshold_msv
        {
            RadiationTier::Severe
        } else if config.mild_threshold_msv.is_finite()
            && self.dose_msv >= config.mild_threshold_msv
        {
            RadiationTier::Mild
        } else {
            RadiationTier::Clear
        }
    }

    /// Returns the damage per second (HP/s) corresponding to the current severity tier.
    pub fn damage_per_sec(&self, config: &DosimeterConfig) -> f64 {
        match self.severity_tier(config) {
            RadiationTier::Clear => 0.0,
            RadiationTier::Mild => sanitize_non_negative(config.mild_damage_per_sec),
            RadiationTier::Severe => sanitize_non_negative(config.severe_damage_per_sec),
            RadiationTier::Lethal => sanitize_non_negative(config.lethal_damage_per_sec),
        }
    }

    /// Resets accumulated dose back to `0.0` mSv.
    pub fn reset(&mut self) {
        self.dose_msv = 0.0;
    }
}

#[inline]
fn is_positive_finite(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

#[inline]
fn sanitize_non_negative(value: f64) -> f64 {
    if is_positive_finite(value) {
        value
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_initial_state_is_clear_and_zero() {
        let cfg = DosimeterConfig::default();
        let state = DosimeterState::new();
        assert_eq!(state.dose_msv(), 0.0);
        assert_eq!(state.severity_tier(&cfg), RadiationTier::Clear);
        assert_eq!(state.damage_per_sec(&cfg), 0.0);
    }

    #[test]
    fn test_exposure_accumulation_and_60hz_determinism() {
        let cfg = DosimeterConfig::default();
        let mut state_batch = DosimeterState::new();
        let mut state_60hz = DosimeterState::new();

        // 1 second at 60 mSv/s: 1x 1000ms vs 60x ~16/17ms (exact 1000ms total)
        state_batch.apply_exposure(&cfg, 60.0, 1000);
        for i in 0..60 {
            let dt = if i % 3 == 0 { 16 } else { 17 }; // 20*16 + 40*17 = 1000ms
            state_60hz.apply_exposure(&cfg, 60.0, dt);
        }

        assert!((state_batch.dose_msv() - 60.0).abs() < 1e-9);
        assert!((state_60hz.dose_msv() - 60.0).abs() < 1e-9);
    }

    #[test]
    fn test_exposure_clamps_to_max_dose() {
        let cfg = DosimeterConfig::default();
        let mut state = DosimeterState::new();

        state.apply_exposure(&cfg, 5000.0, 1000);
        assert_eq!(state.dose_msv(), cfg.max_dose_msv);
    }

    #[test]
    fn test_exposure_ignores_non_finite_negative_and_zero_dt() {
        let cfg = DosimeterConfig::default();
        let mut state = DosimeterState::new();
        state.apply_exposure(&cfg, 50.0, 1000);
        let baseline = state.dose_msv();

        state.apply_exposure(&cfg, f64::NAN, 1000);
        state.apply_exposure(&cfg, f64::INFINITY, 1000);
        state.apply_exposure(&cfg, f64::NEG_INFINITY, 1000);
        state.apply_exposure(&cfg, -25.0, 1000);
        state.apply_exposure(&cfg, 0.0, 1000);
        state.apply_exposure(&cfg, 100.0, 0);

        assert_eq!(state.dose_msv(), baseline);
    }

    #[test]
    fn test_antirad_reduction_clamps_at_zero_and_ignores_invalid_inputs() {
        let cfg = DosimeterConfig::default();
        let mut state = DosimeterState::new();
        state.apply_exposure(&cfg, 150.0, 1000);

        state.apply_antirad(f64::NAN);
        state.apply_antirad(f64::INFINITY);
        state.apply_antirad(f64::NEG_INFINITY);
        state.apply_antirad(-50.0);
        state.apply_antirad(0.0);
        assert_eq!(state.dose_msv(), 150.0);

        state.apply_antirad(40.0);
        assert_eq!(state.dose_msv(), 110.0);

        state.apply_antirad(500.0);
        assert_eq!(state.dose_msv(), 0.0);
    }

    #[test]
    fn test_step_decay_toward_zero_and_invalid_decay_rate() {
        let cfg = DosimeterConfig {
            natural_decay_msv_per_sec: 10.0,
            ..DosimeterConfig::default()
        };
        let mut state = DosimeterState::new();
        state.apply_exposure(&cfg, 25.0, 1000);

        state.step_decay(&cfg, 0);
        assert_eq!(state.dose_msv(), 25.0);

        let invalid_cfg = DosimeterConfig {
            natural_decay_msv_per_sec: -5.0,
            ..cfg
        };
        state.step_decay(&invalid_cfg, 1000);
        assert_eq!(state.dose_msv(), 25.0);

        let nan_cfg = DosimeterConfig {
            natural_decay_msv_per_sec: f64::NAN,
            ..cfg
        };
        state.step_decay(&nan_cfg, 1000);
        assert_eq!(state.dose_msv(), 25.0);

        state.step_decay(&cfg, 1000);
        assert!((state.dose_msv() - 15.0).abs() < 1e-9);

        state.step_decay(&cfg, 5000);
        assert_eq!(state.dose_msv(), 0.0);
    }

    #[test]
    fn test_severity_tier_transitions_and_damage_per_sec() {
        let cfg = DosimeterConfig::default();
        let mut state = DosimeterState::new();

        // Clear (< 100)
        state.apply_exposure(&cfg, 99.9, 1000);
        assert_eq!(state.severity_tier(&cfg), RadiationTier::Clear);
        assert_eq!(state.damage_per_sec(&cfg), 0.0);

        // Mild (>= 100, < 400)
        state.apply_exposure(&cfg, 0.1, 1000);
        assert_eq!(state.severity_tier(&cfg), RadiationTier::Mild);
        assert_eq!(state.damage_per_sec(&cfg), cfg.mild_damage_per_sec);

        // Severe (>= 400, < 800)
        state.apply_exposure(&cfg, 300.0, 1000);
        assert_eq!(state.severity_tier(&cfg), RadiationTier::Severe);
        assert_eq!(state.damage_per_sec(&cfg), cfg.severe_damage_per_sec);

        // Lethal (>= 800)
        state.apply_exposure(&cfg, 400.0, 1000);
        assert_eq!(state.severity_tier(&cfg), RadiationTier::Lethal);
        assert_eq!(state.damage_per_sec(&cfg), cfg.lethal_damage_per_sec);

        // Antirad drops back to Mild
        state.apply_antirad(650.0);
        assert_eq!(state.severity_tier(&cfg), RadiationTier::Mild);
        assert_eq!(state.damage_per_sec(&cfg), cfg.mild_damage_per_sec);
    }

    #[test]
    fn test_reset_and_clone() {
        let cfg = DosimeterConfig::default();
        let mut state = DosimeterState::new();
        state.apply_exposure(&cfg, 500.0, 1000);

        #[allow(clippy::clone_on_copy)]
        let cloned = state.clone();
        assert_eq!(cloned.dose_msv(), 500.0);
        assert_eq!(cloned.severity_tier(&cfg), RadiationTier::Severe);

        state.reset();
        assert_eq!(state.dose_msv(), 0.0);
        assert_eq!(state.severity_tier(&cfg), RadiationTier::Clear);
        assert_eq!(cloned.dose_msv(), 500.0);
    }
}
