//! Zero-allocation, deterministic weapon recoil and spread accumulator
//! for authoritative 60Hz ballistic parity between `LobbyEngine` and UE5 `Client-Mod`.

const RECOVERY_SNAP_EPSILON: f64 = 1e-6;

/// Errors returned when validating recoil profiles or inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoilError {
    /// One or more floating-point inputs were NaN or infinite.
    NonFiniteInput,
    /// One or more profile bounds or rates were negative.
    NegativeParameter,
}

/// Static weapon recoil and spread configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponRecoilProfile {
    pub base_spread_rad: f32,
    pub bloom_per_shot_rad: f32,
    pub max_spread_rad: f32,
    pub pitch_kick_rad: f32,
    pub yaw_kick_rad: f32,
    pub max_pitch_rad: f32,
    pub max_yaw_rad: f32,
    pub recoil_recovery_per_sec: f32,
    pub spread_recovery_per_sec: f32,
    pub ads_multiplier: f32,
    pub crouch_multiplier: f32,
}

impl Default for WeaponRecoilProfile {
    fn default() -> Self {
        Self {
            base_spread_rad: 0.004,
            bloom_per_shot_rad: 0.003,
            max_spread_rad: 0.040,
            pitch_kick_rad: 0.015,
            yaw_kick_rad: 0.006,
            max_pitch_rad: 0.250,
            max_yaw_rad: 0.080,
            recoil_recovery_per_sec: 8.0,
            spread_recovery_per_sec: 10.0,
            ads_multiplier: 0.55,
            crouch_multiplier: 0.75,
        }
    }
}

impl WeaponRecoilProfile {
    /// Validates that all profile fields are finite and non-negative.
    pub fn validate(&self) -> Result<(), RecoilError> {
        let fields = [
            self.base_spread_rad,
            self.bloom_per_shot_rad,
            self.max_spread_rad,
            self.pitch_kick_rad,
            self.yaw_kick_rad,
            self.max_pitch_rad,
            self.max_yaw_rad,
            self.recoil_recovery_per_sec,
            self.spread_recovery_per_sec,
            self.ads_multiplier,
            self.crouch_multiplier,
        ];

        if fields.iter().any(|v| !v.is_finite()) {
            return Err(RecoilError::NonFiniteInput);
        }
        if fields.iter().any(|&v| v < 0.0) {
            return Err(RecoilError::NegativeParameter);
        }
        Ok(())
    }
}

/// Snapshot produced by a single shot event.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RecoilSample {
    pub pitch_rad: f32,
    pub yaw_rad: f32,
    pub spread_rad: f32,
    pub shot_index: u32,
}

/// Per-player deterministic weapon recoil and spread accumulator.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RecoilState {
    pub pitch_rad: f32,
    pub yaw_rad: f32,
    pub bloom_rad: f32,
    pub base_spread_rad: f32,
    pub shot_count: u32,
}

impl RecoilState {
    fn validate_state(&self) -> Result<(), RecoilError> {
        if !self.pitch_rad.is_finite()
            || !self.yaw_rad.is_finite()
            || !self.bloom_rad.is_finite()
            || !self.base_spread_rad.is_finite()
        {
            return Err(RecoilError::NonFiniteInput);
        }
        Ok(())
    }

    /// Applies a single shot's deterministic recoil kick and spread bloom.
    pub fn on_shot(
        &mut self,
        profile: &WeaponRecoilProfile,
        stance_ads: bool,
        stance_crouch: bool,
    ) -> Result<RecoilSample, RecoilError> {
        profile.validate()?;
        self.validate_state()?;

        let mut stance_mult = 1.0_f64;
        if stance_ads {
            stance_mult *= profile.ads_multiplier as f64;
        }
        if stance_crouch {
            stance_mult *= profile.crouch_multiplier as f64;
        }

        let yaw_sign = if self.shot_count.is_multiple_of(2) {
            1.0_f64
        } else {
            -1.0_f64
        };

        let max_pitch = profile.max_pitch_rad as f64;
        let max_yaw = profile.max_yaw_rad as f64;
        let max_spread = profile.max_spread_rad as f64;
        let base_spread = (profile.base_spread_rad as f64).clamp(0.0, max_spread);
        let max_bloom = (max_spread - base_spread).max(0.0);

        let next_pitch = (self.pitch_rad as f64 + (profile.pitch_kick_rad as f64) * stance_mult)
            .clamp(0.0, max_pitch);
        let next_yaw = (self.yaw_rad as f64
            + (profile.yaw_kick_rad as f64) * yaw_sign * stance_mult)
            .clamp(-max_yaw, max_yaw);
        let next_bloom = (self.bloom_rad as f64
            + (profile.bloom_per_shot_rad as f64) * stance_mult)
            .clamp(0.0, max_bloom);

        self.pitch_rad = next_pitch as f32;
        self.yaw_rad = next_yaw as f32;
        self.base_spread_rad = base_spread as f32;
        let mut bloom = next_bloom as f32;
        while bloom > 0.0 {
            let total_spread = self.base_spread_rad + bloom;
            if total_spread.is_finite() && total_spread <= profile.max_spread_rad {
                break;
            }
            bloom = f32::from_bits(bloom.to_bits() - 1);
        }
        self.bloom_rad = bloom;
        self.shot_count = self.shot_count.saturating_add(1);

        Ok(RecoilSample {
            pitch_rad: self.pitch_rad,
            yaw_rad: self.yaw_rad,
            spread_rad: self.current_spread_rad(),
            shot_index: self.shot_count,
        })
    }

    /// Advances deterministic exponential recovery toward zero over `dt_ms`.
    /// `dt_ms == 0` is a strict no-op.
    pub fn step_recovery(
        &mut self,
        profile: &WeaponRecoilProfile,
        dt_ms: u32,
    ) -> Result<(), RecoilError> {
        profile.validate()?;
        self.validate_state()?;

        if dt_ms == 0 {
            return Ok(());
        }

        let dt_s = (dt_ms as f64) / 1000.0;
        let recoil_decay = (-(profile.recoil_recovery_per_sec as f64) * dt_s).exp();
        let spread_decay = (-(profile.spread_recovery_per_sec as f64) * dt_s).exp();

        let snap_zero = |v: f64| -> f32 {
            if v.abs() < RECOVERY_SNAP_EPSILON {
                0.0
            } else {
                v as f32
            }
        };

        self.pitch_rad = snap_zero((self.pitch_rad as f64) * recoil_decay);
        self.yaw_rad = snap_zero((self.yaw_rad as f64) * recoil_decay);
        self.bloom_rad = snap_zero((self.bloom_rad as f64) * spread_decay);

        Ok(())
    }

    /// Returns the current total spread in radians (`base_spread_rad + bloom_rad`).
    pub fn current_spread_rad(&self) -> f32 {
        self.base_spread_rad + self.bloom_rad
    }

    /// Resets all accumulated recoil, bloom, and shot counter state to zero.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shot_accumulation_and_deterministic_parity() {
        let profile = WeaponRecoilProfile::default();
        let mut a = RecoilState::default();
        let mut b = RecoilState::default();

        for i in 1..=5 {
            let sa = a.on_shot(&profile, false, false).unwrap();
            let sb = b.on_shot(&profile, false, false).unwrap();
            assert_eq!(sa, sb);
            assert_eq!(sa.shot_index, i);
        }

        assert!(a.pitch_rad > 0.0);
        assert!(a.current_spread_rad() > profile.base_spread_rad);
    }

    #[test]
    fn stance_multipliers_reduce_kick_and_bloom() {
        let profile = WeaponRecoilProfile::default();

        let mut hip = RecoilState::default();
        let mut ads = RecoilState::default();
        let mut crouch = RecoilState::default();
        let mut ads_crouch = RecoilState::default();

        let s_hip = hip.on_shot(&profile, false, false).unwrap();
        let s_ads = ads.on_shot(&profile, true, false).unwrap();
        let s_crouch = crouch.on_shot(&profile, false, true).unwrap();
        let s_both = ads_crouch.on_shot(&profile, true, true).unwrap();

        assert!(s_ads.pitch_rad < s_hip.pitch_rad);
        assert!(s_crouch.pitch_rad < s_hip.pitch_rad);
        assert!(s_both.pitch_rad < s_ads.pitch_rad);
        assert!(s_both.pitch_rad < s_crouch.pitch_rad);
        assert!(s_both.spread_rad < s_hip.spread_rad);
    }

    #[test]
    fn finite_clamping_respects_max_bounds() {
        let profile = WeaponRecoilProfile::default();
        let mut state = RecoilState::default();

        for _ in 0..200 {
            let sample = state.on_shot(&profile, false, false).unwrap();
            assert!(sample.pitch_rad.is_finite());
            assert!(sample.yaw_rad.is_finite());
            assert!(sample.spread_rad.is_finite());
            assert!(sample.pitch_rad <= profile.max_pitch_rad);
            assert!(sample.yaw_rad.abs() <= profile.max_yaw_rad);
            assert!(sample.spread_rad <= profile.max_spread_rad);
        }
    }

    #[test]
    fn rejects_non_finite_and_negative_inputs_without_mutating_state() {
        let valid = WeaponRecoilProfile::default();
        let mut state = RecoilState::default();
        let initial = state.on_shot(&valid, false, false).unwrap();

        let nan_profile = WeaponRecoilProfile {
            pitch_kick_rad: f32::NAN,
            ..valid
        };
        assert_eq!(
            state.on_shot(&nan_profile, false, false),
            Err(RecoilError::NonFiniteInput)
        );
        assert_eq!(state.pitch_rad, initial.pitch_rad);

        let inf_profile = WeaponRecoilProfile {
            recoil_recovery_per_sec: f32::INFINITY,
            ..valid
        };
        assert_eq!(
            state.step_recovery(&inf_profile, 16),
            Err(RecoilError::NonFiniteInput)
        );
        assert_eq!(state.pitch_rad, initial.pitch_rad);

        let neg_profile = WeaponRecoilProfile {
            max_spread_rad: -0.1,
            ..valid
        };
        assert_eq!(
            state.on_shot(&neg_profile, false, false),
            Err(RecoilError::NegativeParameter)
        );
    }

    #[test]
    fn recovery_decay_and_zero_dt_noop() {
        let profile = WeaponRecoilProfile::default();
        let mut state = RecoilState::default();
        for _ in 0..4 {
            state.on_shot(&profile, false, false).unwrap();
        }

        let before_noop = state;
        state.step_recovery(&profile, 0).unwrap();
        assert_eq!(state, before_noop);

        // 60Hz steps (16ms) should monotonically decay pitch and bloom toward zero.
        let mut prev_pitch = state.pitch_rad;
        let mut prev_bloom = state.bloom_rad;
        for _ in 0..120 {
            state.step_recovery(&profile, 16).unwrap();
            assert!(state.pitch_rad <= prev_pitch);
            assert!(state.bloom_rad <= prev_bloom);
            prev_pitch = state.pitch_rad;
            prev_bloom = state.bloom_rad;
        }
        assert_eq!(state.pitch_rad, 0.0);
        assert_eq!(state.yaw_rad, 0.0);
        assert_eq!(state.bloom_rad, 0.0);
        assert_eq!(state.current_spread_rad(), profile.base_spread_rad);
    }

    #[test]
    fn reset_and_clone_behave_cleanly() {
        let profile = WeaponRecoilProfile::default();
        let mut state = RecoilState::default();
        state.on_shot(&profile, true, false).unwrap();
        let cloned = state;

        state.reset();
        assert_eq!(state, RecoilState::default());
        assert_eq!(state.current_spread_rad(), 0.0);
        assert!(cloned.pitch_rad > 0.0);
        assert_eq!(cloned.shot_count, 1);
    }

    #[test]
    fn spread_clamping_handles_f32_one_ulp_rounding() {
        let profile = WeaponRecoilProfile {
            base_spread_rad: f32::from_bits(0x3b58053c),
            bloom_per_shot_rad: f32::from_bits(0x3ca4d067),
            max_spread_rad: f32::from_bits(0x3ca4d067),
            ..WeaponRecoilProfile::default()
        };
        let mut state = RecoilState::default();
        let sample = state.on_shot(&profile, false, false).unwrap();

        assert!(sample.spread_rad.is_finite());
        assert!(sample.spread_rad <= profile.max_spread_rad);
        assert_eq!(state.current_spread_rad(), sample.spread_rad);
        assert!(state.current_spread_rad() <= profile.max_spread_rad);
    }

    #[test]
    fn spread_clamping_handles_f32_max_overflow() {
        let profile = WeaponRecoilProfile {
            base_spread_rad: f32::from_bits(0x7efffffb),
            bloom_per_shot_rad: f32::MAX,
            max_spread_rad: f32::MAX,
            ..WeaponRecoilProfile::default()
        };
        let mut state = RecoilState::default();
        let sample = state.on_shot(&profile, false, false).unwrap();

        assert!(sample.spread_rad.is_finite());
        assert!(sample.spread_rad <= profile.max_spread_rad);
        assert_eq!(state.current_spread_rad(), sample.spread_rad);
        assert!(state.current_spread_rad() <= profile.max_spread_rad);
    }
}
