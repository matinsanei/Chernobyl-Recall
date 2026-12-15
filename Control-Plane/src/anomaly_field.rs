//! Authoritative zero-allocation S.T.A.L.K.E.R. 2 Zone Royale anomaly field evaluator.
//!
//! Operates in meter-scale world coordinates (`x_m`, `y_m`, `z_m`) with a
//! pre-allocated fixed-capacity slot array and deterministic state machine:
//! `Idle -> Armed -> Triggered -> Cooldown -> Idle`.

use std::fmt;

/// Default pre-allocated anomaly field capacity when using `AnomalyFieldRegistry::default()`.
pub const DEFAULT_ANOMALY_CAPACITY: usize = 256;

/// Supported S.T.A.L.K.E.R. 2 Zone Royale anomaly archetypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnomalyKind {
    Electro,
    Burner,
    Vortex,
    Acid,
    Psi,
}

impl AnomalyKind {
    /// Default lifecycle phase timings (in ms) for each anomaly archetype.
    #[must_use]
    pub const fn default_timing(self) -> AnomalyTiming {
        match self {
            Self::Electro => AnomalyTiming {
                idle_ms: 2_000,
                armed_ms: 400,
                triggered_ms: 250,
                cooldown_ms: 1_350,
            },
            Self::Burner => AnomalyTiming {
                idle_ms: 1_500,
                armed_ms: 500,
                triggered_ms: 1_000,
                cooldown_ms: 1_500,
            },
            Self::Vortex => AnomalyTiming {
                idle_ms: 2_500,
                armed_ms: 800,
                triggered_ms: 600,
                cooldown_ms: 2_100,
            },
            Self::Acid => AnomalyTiming {
                idle_ms: 1_000,
                armed_ms: 300,
                triggered_ms: 1_200,
                cooldown_ms: 1_000,
            },
            Self::Psi => AnomalyTiming {
                idle_ms: 1_800,
                armed_ms: 600,
                triggered_ms: 1_500,
                cooldown_ms: 1_600,
            },
        }
    }

    /// Returns `(damage, radiation, radial_impulse)` at the center when `Triggered`.
    /// Negative `radial_impulse` indicates an inward pull (e.g. `Vortex`).
    #[must_use]
    pub const fn base_effects(self) -> (f32, f32, f32) {
        match self {
            Self::Electro => (45.0, 0.0, 12.0),
            Self::Burner => (35.0, 0.0, 4.0),
            Self::Vortex => (30.0, 2.0, -18.0),
            Self::Acid => (25.0, 8.0, 0.0),
            Self::Psi => (20.0, 18.0, 0.0),
        }
    }
}

/// Deterministic lifecycle state for an anomaly field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnomalyState {
    Idle,
    Armed,
    Triggered,
    Cooldown,
}

/// Phase durations in milliseconds for an anomaly field's state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnomalyTiming {
    pub idle_ms: u32,
    pub armed_ms: u32,
    pub triggered_ms: u32,
    pub cooldown_ms: u32,
}

impl AnomalyTiming {
    /// Total duration of one full `Idle -> Armed -> Triggered -> Cooldown -> Idle` cycle.
    #[must_use]
    pub const fn total_cycle_ms(self) -> u64 {
        self.idle_ms as u64
            + self.armed_ms as u64
            + self.triggered_ms as u64
            + self.cooldown_ms as u64
    }
}

/// Output of sampling all active anomaly fields at a 3D world position (meters).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnomalySample {
    pub damage: f32,
    pub radiation: f32,
    pub impulse_x: f32,
    pub impulse_y: f32,
    pub impulse_z: f32,
    pub active_hits: u32,
}

/// Errors returned when registering an anomaly field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnomalyRegistryError {
    InvalidCoordinate,
    InvalidRadius,
    InvalidTiming,
    CapacityExceeded,
}

impl fmt::Display for AnomalyRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCoordinate => write!(f, "anomaly coordinates must be finite"),
            Self::InvalidRadius => write!(f, "anomaly radius must be finite and > 0"),
            Self::InvalidTiming => write!(f, "anomaly timing cycle must be > 0 ms"),
            Self::CapacityExceeded => write!(f, "anomaly field registry capacity exceeded"),
        }
    }
}

impl std::error::Error for AnomalyRegistryError {}

/// Individual anomaly field entry stored in the pre-allocated registry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnomalyField {
    pub kind: AnomalyKind,
    pub x_m: f32,
    pub y_m: f32,
    pub z_m: f32,
    pub radius_m: f32,
    pub state: AnomalyState,
    pub state_elapsed_ms: u32,
    pub timing: AnomalyTiming,
}

impl AnomalyField {
    #[inline]
    const fn current_phase_duration_ms(&self) -> u32 {
        match self.state {
            AnomalyState::Idle => self.timing.idle_ms,
            AnomalyState::Armed => self.timing.armed_ms,
            AnomalyState::Triggered => self.timing.triggered_ms,
            AnomalyState::Cooldown => self.timing.cooldown_ms,
        }
    }

    #[inline]
    fn advance_state(&mut self) {
        self.state = match self.state {
            AnomalyState::Idle => AnomalyState::Armed,
            AnomalyState::Armed => AnomalyState::Triggered,
            AnomalyState::Triggered => AnomalyState::Cooldown,
            AnomalyState::Cooldown => AnomalyState::Idle,
        };
    }

    fn step_ms(&mut self, dt_ms: u64) {
        let total_cycle = self.timing.total_cycle_ms();
        if total_cycle == 0 || dt_ms == 0 {
            return;
        }

        let mut remaining = dt_ms % total_cycle;
        // At most 8 phase transitions can occur within a single reduced cycle.
        for _ in 0..8 {
            let phase_dur = u64::from(self.current_phase_duration_ms());
            if phase_dur == 0 {
                self.advance_state();
                self.state_elapsed_ms = 0;
                continue;
            }
            if remaining == 0 {
                break;
            }

            let elapsed = u64::from(self.state_elapsed_ms);
            let rem_in_phase = phase_dur.saturating_sub(elapsed);
            if remaining >= rem_in_phase {
                remaining -= rem_in_phase;
                self.advance_state();
                self.state_elapsed_ms = 0;
            } else {
                self.state_elapsed_ms = (elapsed + remaining) as u32;
                break;
            }
        }
    }
}

/// Zero-allocation, pre-allocated fixed-capacity anomaly field evaluator.
#[derive(Debug)]
pub struct AnomalyFieldRegistry {
    fields: Vec<AnomalyField>,
    capacity: usize,
}

impl AnomalyFieldRegistry {
    /// Creates a new registry with pre-allocated fixed capacity.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            fields: Vec::with_capacity(capacity),
            capacity,
        }
    }

    /// Returns the number of registered anomaly fields.
    #[must_use]
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Returns `true` if no anomaly fields are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// Returns the fixed pre-allocated capacity of this registry.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns a slice of all registered anomaly fields.
    #[must_use]
    pub fn fields(&self) -> &[AnomalyField] {
        &self.fields
    }

    /// Registers a new anomaly field with default timing for its `AnomalyKind`.
    pub fn register_field(
        &mut self,
        kind: AnomalyKind,
        x_m: f32,
        y_m: f32,
        z_m: f32,
        radius_m: f32,
    ) -> Result<usize, AnomalyRegistryError> {
        self.register_field_with_timing(kind, x_m, y_m, z_m, radius_m, kind.default_timing())
    }

    /// Registers a new anomaly field with explicit phase timings.
    pub fn register_field_with_timing(
        &mut self,
        kind: AnomalyKind,
        x_m: f32,
        y_m: f32,
        z_m: f32,
        radius_m: f32,
        timing: AnomalyTiming,
    ) -> Result<usize, AnomalyRegistryError> {
        if !x_m.is_finite() || !y_m.is_finite() || !z_m.is_finite() {
            return Err(AnomalyRegistryError::InvalidCoordinate);
        }
        if !radius_m.is_finite() || radius_m <= 0.0 {
            return Err(AnomalyRegistryError::InvalidRadius);
        }
        if timing.total_cycle_ms() == 0 {
            return Err(AnomalyRegistryError::InvalidTiming);
        }
        if self.fields.len() >= self.capacity {
            return Err(AnomalyRegistryError::CapacityExceeded);
        }

        let idx = self.fields.len();
        self.fields.push(AnomalyField {
            kind,
            x_m,
            y_m,
            z_m,
            radius_m,
            state: AnomalyState::Idle,
            state_elapsed_ms: 0,
            timing,
        });
        Ok(idx)
    }

    /// Clears all registered fields while preserving pre-allocated capacity.
    pub fn clear(&mut self) {
        self.fields.clear();
    }

    /// Advances all anomaly state machines deterministically by `dt_ms` milliseconds.
    pub fn step_ms(&mut self, dt_ms: u64) {
        if dt_ms == 0 {
            return;
        }
        for field in &mut self.fields {
            field.step_ms(dt_ms);
        }
    }

    /// Evaluates cumulative damage, radiation, and radial impulse at `(x_m, y_m, z_m)`.
    #[must_use]
    pub fn sample_at(&self, x_m: f32, y_m: f32, z_m: f32) -> AnomalySample {
        if !x_m.is_finite() || !y_m.is_finite() || !z_m.is_finite() {
            return AnomalySample::default();
        }

        let x = f64::from(x_m);
        let y = f64::from(y_m);
        let z = f64::from(z_m);

        let mut sample = AnomalySample::default();
        for field in &self.fields {
            if field.state != AnomalyState::Triggered {
                continue;
            }

            let dx = x - f64::from(field.x_m);
            let dy = y - f64::from(field.y_m);
            let dz = z - f64::from(field.z_m);
            let radius = f64::from(field.radius_m);
            let dist_sq = dx * dx + dy * dy + dz * dz;
            let radius_sq = radius * radius;
            if dist_sq >= radius_sq {
                continue;
            }

            let dist = dist_sq.sqrt();
            let falloff = (1.0 - dist / radius).clamp(0.0, 1.0);
            let (base_damage, base_radiation, base_impulse) = field.kind.base_effects();

            sample.damage += (f64::from(base_damage) * falloff) as f32;
            sample.radiation += (f64::from(base_radiation) * falloff) as f32;
            if dist > 1e-5 {
                let inv_dist = 1.0 / dist;
                let scaled_impulse = f64::from(base_impulse) * falloff;
                sample.impulse_x += (dx * inv_dist * scaled_impulse) as f32;
                sample.impulse_y += (dy * inv_dist * scaled_impulse) as f32;
                sample.impulse_z += (dz * inv_dist * scaled_impulse) as f32;
            }
            sample.active_hits = sample.active_hits.saturating_add(1);
        }
        sample
    }
}

impl Default for AnomalyFieldRegistry {
    fn default() -> Self {
        Self::new(DEFAULT_ANOMALY_CAPACITY)
    }
}

impl Clone for AnomalyFieldRegistry {
    fn clone(&self) -> Self {
        let mut fields = Vec::with_capacity(self.capacity);
        fields.extend_from_slice(&self.fields);
        Self {
            fields,
            capacity: self.capacity,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_register_rejects_nan_and_infinite_coordinates() {
        let mut reg = AnomalyFieldRegistry::new(8);
        assert_eq!(
            reg.register_field(AnomalyKind::Electro, f32::NAN, 0.0, 0.0, 5.0),
            Err(AnomalyRegistryError::InvalidCoordinate)
        );
        assert_eq!(
            reg.register_field(AnomalyKind::Burner, 0.0, f32::INFINITY, 0.0, 5.0),
            Err(AnomalyRegistryError::InvalidCoordinate)
        );
        assert_eq!(
            reg.register_field(AnomalyKind::Acid, 0.0, 0.0, f32::NEG_INFINITY, 5.0),
            Err(AnomalyRegistryError::InvalidCoordinate)
        );
        assert!(reg.is_empty());
    }

    #[test]
    fn test_register_rejects_invalid_radius_and_capacity_overflow() {
        let mut reg = AnomalyFieldRegistry::new(1);
        assert_eq!(
            reg.register_field(AnomalyKind::Vortex, 0.0, 0.0, 0.0, 0.0),
            Err(AnomalyRegistryError::InvalidRadius)
        );
        assert_eq!(
            reg.register_field(AnomalyKind::Vortex, 0.0, 0.0, 0.0, -3.5),
            Err(AnomalyRegistryError::InvalidRadius)
        );
        assert_eq!(
            reg.register_field(AnomalyKind::Vortex, 0.0, 0.0, 0.0, f32::NAN),
            Err(AnomalyRegistryError::InvalidRadius)
        );
        assert_eq!(
            reg.register_field(AnomalyKind::Vortex, 0.0, 0.0, 0.0, f32::INFINITY),
            Err(AnomalyRegistryError::InvalidRadius)
        );

        assert_eq!(
            reg.register_field(AnomalyKind::Psi, 1.0, 2.0, 3.0, 4.0),
            Ok(0)
        );
        assert_eq!(
            reg.register_field(AnomalyKind::Electro, 5.0, 6.0, 7.0, 4.0),
            Err(AnomalyRegistryError::CapacityExceeded)
        );
        assert_eq!(reg.len(), 1);
    }

    #[test]
    fn test_state_cycle_idle_armed_triggered_cooldown_idle() {
        let mut reg = AnomalyFieldRegistry::new(4);
        let timing = AnomalyTiming {
            idle_ms: 1000,
            armed_ms: 500,
            triggered_ms: 250,
            cooldown_ms: 1250,
        };
        reg.register_field_with_timing(AnomalyKind::Electro, 0.0, 0.0, 0.0, 5.0, timing)
            .expect("valid field");

        assert_eq!(reg.fields()[0].state, AnomalyState::Idle);

        reg.step_ms(1000);
        assert_eq!(reg.fields()[0].state, AnomalyState::Armed);

        reg.step_ms(500);
        assert_eq!(reg.fields()[0].state, AnomalyState::Triggered);

        reg.step_ms(250);
        assert_eq!(reg.fields()[0].state, AnomalyState::Cooldown);

        reg.step_ms(1250);
        assert_eq!(reg.fields()[0].state, AnomalyState::Idle);
        assert_eq!(reg.fields()[0].state_elapsed_ms, 0);
    }

    #[test]
    fn test_state_cycle_timing_parity_short_vs_long_steps() {
        let timing = AnomalyTiming {
            idle_ms: 800,
            armed_ms: 400,
            triggered_ms: 300,
            cooldown_ms: 1500,
        };

        let mut short_reg = AnomalyFieldRegistry::new(4);
        short_reg
            .register_field_with_timing(AnomalyKind::Burner, 0.0, 0.0, 0.0, 6.0, timing)
            .expect("valid field");

        let mut long_reg = short_reg.clone();

        // Advance 7,350 ms via 147 short 50 ms steps vs 1 single 7,350 ms step.
        for _ in 0..147 {
            short_reg.step_ms(50);
        }
        long_reg.step_ms(7_350);

        assert_eq!(short_reg.fields()[0].state, long_reg.fields()[0].state);
        assert_eq!(
            short_reg.fields()[0].state_elapsed_ms,
            long_reg.fields()[0].state_elapsed_ms
        );
    }

    #[test]
    fn test_sample_at_radial_falloff_and_out_of_range() {
        let mut reg = AnomalyFieldRegistry::new(4);
        let timing = AnomalyTiming {
            idle_ms: 100,
            armed_ms: 100,
            triggered_ms: 500,
            cooldown_ms: 100,
        };
        reg.register_field_with_timing(AnomalyKind::Burner, 10.0, 0.0, 0.0, 10.0, timing)
            .expect("valid field");

        // Dormant in Idle -> zero damage.
        assert_eq!(reg.sample_at(10.0, 0.0, 0.0).damage, 0.0);

        // Advance into Triggered.
        reg.step_ms(250);
        assert_eq!(reg.fields()[0].state, AnomalyState::Triggered);

        let center = reg.sample_at(10.0, 0.0, 0.0);
        let mid = reg.sample_at(15.0, 0.0, 0.0);
        let edge = reg.sample_at(20.0, 0.0, 0.0);
        let outside = reg.sample_at(25.0, 0.0, 0.0);

        assert!(center.damage > mid.damage);
        assert!(mid.damage > 0.0);
        assert!((mid.damage - center.damage * 0.5).abs() < 1e-4);
        assert_eq!(edge.damage, 0.0);
        assert_eq!(outside.damage, 0.0);
        assert_eq!(center.active_hits, 1);
        assert_eq!(outside.active_hits, 0);
    }

    #[test]
    fn test_sample_at_non_finite_coords_safe_zero() {
        let mut reg = AnomalyFieldRegistry::new(4);
        let timing = AnomalyTiming {
            idle_ms: 10,
            armed_ms: 10,
            triggered_ms: 500,
            cooldown_ms: 10,
        };
        reg.register_field_with_timing(AnomalyKind::Psi, 0.0, 0.0, 0.0, 10.0, timing)
            .expect("valid field");
        reg.step_ms(30);

        assert_eq!(reg.sample_at(f32::NAN, 0.0, 0.0), AnomalySample::default());
        assert_eq!(
            reg.sample_at(0.0, f32::INFINITY, 0.0),
            AnomalySample::default()
        );
    }

    #[test]
    fn test_vortex_inward_vs_electro_outward_impulse() {
        let timing = AnomalyTiming {
            idle_ms: 10,
            armed_ms: 10,
            triggered_ms: 500,
            cooldown_ms: 10,
        };
        let mut reg = AnomalyFieldRegistry::new(4);
        reg.register_field_with_timing(AnomalyKind::Vortex, 0.0, 0.0, 0.0, 10.0, timing)
            .expect("valid vortex");
        reg.register_field_with_timing(AnomalyKind::Electro, 100.0, 0.0, 0.0, 10.0, timing)
            .expect("valid electro");
        reg.step_ms(30);

        // Player at +4m on X axis from Vortex at origin -> pulled toward origin (negative X).
        let vortex_sample = reg.sample_at(4.0, 0.0, 0.0);
        assert!(vortex_sample.impulse_x < 0.0);

        // Player at +4m on X axis from Electro at (100, 0, 0) -> pushed outward (positive X).
        let electro_sample = reg.sample_at(104.0, 0.0, 0.0);
        assert!(electro_sample.impulse_x > 0.0);
    }

    #[test]
    fn test_clone_preserves_full_preallocated_capacity() {
        let mut reg = AnomalyFieldRegistry::new(64);
        reg.register_field(AnomalyKind::Acid, 0.0, 0.0, 0.0, 5.0)
            .expect("valid field");

        let mut cloned = reg.clone();
        assert_eq!(cloned.len(), 1);
        assert_eq!(cloned.capacity(), 64);
        assert_eq!(cloned.fields.capacity(), 64);

        // Registering up to capacity 64 must succeed without reallocation.
        for i in 1..64 {
            assert_eq!(
                cloned.register_field(AnomalyKind::Acid, i as f32 * 20.0, 0.0, 0.0, 5.0),
                Ok(i)
            );
        }
        assert_eq!(cloned.fields.capacity(), 64);
    }

    #[test]
    fn test_overlapping_fields_accumulate_and_clear_preserves_capacity() {
        let timing = AnomalyTiming {
            idle_ms: 10,
            armed_ms: 10,
            triggered_ms: 500,
            cooldown_ms: 10,
        };
        let mut reg = AnomalyFieldRegistry::new(16);
        reg.register_field_with_timing(AnomalyKind::Acid, 0.0, 0.0, 0.0, 10.0, timing)
            .expect("valid acid");
        reg.register_field_with_timing(AnomalyKind::Psi, 0.0, 0.0, 0.0, 10.0, timing)
            .expect("valid psi");
        reg.step_ms(25);

        let sample = reg.sample_at(0.0, 0.0, 0.0);
        assert_eq!(sample.active_hits, 2);
        assert!((sample.damage - 45.0).abs() < 1e-4);
        assert!((sample.radiation - 26.0).abs() < 1e-4);

        reg.clear();
        assert!(reg.is_empty());
        assert_eq!(reg.fields.capacity(), 16);
    }

    #[test]
    fn test_register_rejects_zero_total_timing() {
        let mut reg = AnomalyFieldRegistry::new(4);
        let zero_timing = AnomalyTiming {
            idle_ms: 0,
            armed_ms: 0,
            triggered_ms: 0,
            cooldown_ms: 0,
        };
        assert_eq!(
            reg.register_field_with_timing(AnomalyKind::Electro, 0.0, 0.0, 0.0, 5.0, zero_timing),
            Err(AnomalyRegistryError::InvalidTiming)
        );
    }

    #[test]
    fn test_zero_duration_armed_phase_and_zero_remainder_step() {
        let mut reg = AnomalyFieldRegistry::new(4);
        let timing = AnomalyTiming {
            idle_ms: 1,
            armed_ms: 0,
            triggered_ms: 1,
            cooldown_ms: 1,
        };
        reg.register_field_with_timing(AnomalyKind::Electro, 0.0, 0.0, 0.0, 5.0, timing)
            .expect("valid field");

        // dt_ms == 0 must remain an explicit no-op.
        reg.step_ms(0);
        assert_eq!(reg.fields()[0].state, AnomalyState::Idle);

        // Stepping 1ms from Idle (1ms) should skip Armed (0ms) and land in Triggered.
        reg.step_ms(1);
        assert_eq!(reg.fields()[0].state, AnomalyState::Triggered);
        let sample = reg.sample_at(0.0, 0.0, 0.0);
        assert_eq!(sample.active_hits, 1);
        assert!((sample.damage - 45.0).abs() < 1e-4);

        // Positive update whose cycle remainder is zero when starting on a 0ms phase.
        let mut reg2 = AnomalyFieldRegistry::new(4);
        let zero_idle_timing = AnomalyTiming {
            idle_ms: 0,
            armed_ms: 0,
            triggered_ms: 1,
            cooldown_ms: 1,
        };
        reg2.register_field_with_timing(AnomalyKind::Electro, 0.0, 0.0, 0.0, 5.0, zero_idle_timing)
            .expect("valid field");

        reg2.step_ms(0);
        assert_eq!(reg2.fields()[0].state, AnomalyState::Idle);

        reg2.step_ms(2);
        assert_eq!(reg2.fields()[0].state, AnomalyState::Triggered);
        assert_eq!(reg2.sample_at(0.0, 0.0, 0.0).active_hits, 1);
    }

    #[test]
    fn test_sample_at_extreme_radii_f64_intermediates() {
        let timing = AnomalyTiming {
            idle_ms: 1,
            armed_ms: 0,
            triggered_ms: 100,
            cooldown_ms: 1,
        };

        // Tiny radius 1e-23_f32: square underflows in f32 but succeeds in f64.
        let mut tiny_reg = AnomalyFieldRegistry::new(2);
        tiny_reg
            .register_field_with_timing(AnomalyKind::Electro, 0.0, 0.0, 0.0, 1e-23_f32, timing)
            .expect("valid tiny radius");
        tiny_reg.step_ms(1);
        assert_eq!(tiny_reg.fields()[0].state, AnomalyState::Triggered);
        let tiny_hit = tiny_reg.sample_at(0.0, 0.0, 0.0);
        assert_eq!(tiny_hit.active_hits, 1);
        assert!((tiny_hit.damage - 45.0).abs() < 1e-4);

        // Large radius 1e20_f32 and distance 5e19_f32: squares overflow in f32 but succeed in f64.
        let mut large_reg = AnomalyFieldRegistry::new(2);
        large_reg
            .register_field_with_timing(AnomalyKind::Electro, 0.0, 0.0, 0.0, 1e20_f32, timing)
            .expect("valid large radius");
        large_reg.step_ms(1);
        assert_eq!(large_reg.fields()[0].state, AnomalyState::Triggered);
        let large_hit = large_reg.sample_at(5e19_f32, 0.0, 0.0);
        assert_eq!(large_hit.active_hits, 1);
        assert!((large_hit.damage - 22.5).abs() < 1e-3);
    }
}
