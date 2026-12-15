//! Authoritative stack-allocated ballistic damage and armor mitigation resolver.
//!
//! Designed for zero-heap-allocation hot paths in the 60 Hz lobby tick loop,
//! matching the `HitZone` wire enum in `Shared/NetworkPackets.hpp` and meter-scale
//! coordinates used in `Control-Plane/src/lobby.rs`.

/// Hit-zone classification matching `chernobyl::net::HitZone` in `Shared/NetworkPackets.hpp`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HitZone {
    None = 0,
    Head = 1,
    Thorax = 2,
    Limb = 3,
    Armor = 4,
}

impl HitZone {
    /// Returns the damage multiplier for this hit zone.
    #[must_use]
    pub const fn damage_multiplier(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Head => 2.0,
            Self::Thorax => 1.0,
            Self::Limb => 0.75,
            Self::Armor => 1.0,
        }
    }

    /// Returns whether body armor durability can absorb damage for this hit zone.
    #[must_use]
    pub const fn is_armored_zone(self) -> bool {
        matches!(self, Self::Thorax | Self::Armor)
    }
}

/// Weapon ballistic parameters in meter-scale world units.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BallisticProfile {
    /// Base damage at or within `effective_range_m`.
    pub base_damage: f32,
    /// Range (meters) within which full `base_damage` applies.
    pub effective_range_m: f32,
    /// Range (meters) at or beyond which damage clamps to `min_damage_ratio`.
    pub max_range_m: f32,
    /// Minimum damage ratio at `>= max_range_m`, clamped to `[0.0, 1.0]`.
    pub min_damage_ratio: f32,
    /// Fraction of incoming damage absorbed by armor durability, clamped to `[0.0, 1.0]`.
    pub armor_absorption: f32,
}

impl BallisticProfile {
    /// Validates that all profile fields are finite and non-negative where required.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.base_damage.is_finite()
            && self.base_damage >= 0.0
            && self.effective_range_m.is_finite()
            && self.effective_range_m >= 0.0
            && self.max_range_m.is_finite()
            && self.max_range_m >= 0.0
            && self.min_damage_ratio.is_finite()
            && self.armor_absorption.is_finite()
    }
}

/// Target health and armor durability state.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VitalState {
    pub health: f32,
    pub armor: f32,
}

impl VitalState {
    #[must_use]
    pub const fn new(health: f32, armor: f32) -> Self {
        Self { health, armor }
    }

    #[must_use]
    pub fn is_valid(self) -> bool {
        self.health.is_finite() && self.armor.is_finite()
    }
}

/// Authoritative outcome of resolving a single ballistic hit.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DamageOutcome {
    pub health_damage: f32,
    pub armor_damage: f32,
    pub next_state: VitalState,
    pub is_lethal: bool,
}

/// Computes the distance falloff multiplier in `[min_damage_ratio.clamp(0.0, 1.0), 1.0]`.
#[must_use]
fn compute_distance_falloff(profile: BallisticProfile, distance_m: f32) -> f32 {
    let min_ratio = profile.min_damage_ratio.clamp(0.0, 1.0);
    if distance_m <= profile.effective_range_m || profile.max_range_m <= profile.effective_range_m {
        return 1.0;
    }
    if distance_m >= profile.max_range_m {
        return min_ratio;
    }
    let span = profile.max_range_m - profile.effective_range_m;
    let t = (distance_m - profile.effective_range_m) / span;
    1.0 - t * (1.0 - min_ratio)
}

/// Resolves authoritative ballistic damage with meter-scale distance falloff,
/// hit-zone multipliers, and armor durability absorption.
///
/// Returns `None` if any numeric input is non-finite (`NaN` / `inf`), if
/// `distance_m < 0.0`, or if `profile` has negative damage/range values.
#[must_use]
pub fn resolve_ballistic_hit(
    profile: BallisticProfile,
    state: VitalState,
    hit_zone: HitZone,
    distance_m: f32,
) -> Option<DamageOutcome> {
    if !distance_m.is_finite() || distance_m < 0.0 || !profile.is_valid() || !state.is_valid() {
        return None;
    }

    let hp_avail = state.health.max(0.0);
    let armor_avail = state.armor.max(0.0);

    let falloff = compute_distance_falloff(profile, distance_m);
    let raw_damage = profile.base_damage * falloff * hit_zone.damage_multiplier();

    let armor_damage = if raw_damage > 0.0 && armor_avail > 0.0 && hit_zone.is_armored_zone() {
        let absorption = profile.armor_absorption.clamp(0.0, 1.0);
        (raw_damage * absorption).min(armor_avail)
    } else {
        0.0
    };

    let remaining_damage = (raw_damage - armor_damage).max(0.0);
    let health_damage = remaining_damage.min(hp_avail);

    let next_health = (hp_avail - health_damage).max(0.0);
    let next_armor = (armor_avail - armor_damage).max(0.0);

    Some(DamageOutcome {
        health_damage,
        armor_damage,
        next_state: VitalState::new(next_health, next_armor),
        is_lethal: next_health <= 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rifle_profile() -> BallisticProfile {
        BallisticProfile {
            base_damage: 40.0,
            effective_range_m: 30.0,
            max_range_m: 130.0,
            min_damage_ratio: 0.5,
            armor_absorption: 0.6,
        }
    }

    #[test]
    fn headshot_and_limb_multipliers_scale_base_damage() {
        let profile = rifle_profile();
        let unarmored = VitalState::new(100.0, 0.0);

        let head = resolve_ballistic_hit(profile, unarmored, HitZone::Head, 10.0)
            .expect("valid headshot should resolve");
        assert!((head.health_damage - 80.0).abs() < 1e-5);
        assert!((head.next_state.health - 20.0).abs() < 1e-5);
        assert!(!head.is_lethal);

        let limb = resolve_ballistic_hit(profile, unarmored, HitZone::Limb, 10.0)
            .expect("valid limb hit should resolve");
        assert!((limb.health_damage - 30.0).abs() < 1e-5);
        assert!((limb.next_state.health - 70.0).abs() < 1e-5);
        assert!(!limb.is_lethal);
    }

    #[test]
    fn distance_falloff_clamps_within_effective_and_beyond_max_range() {
        let profile = rifle_profile();
        let unarmored = VitalState::new(100.0, 0.0);

        let close = resolve_ballistic_hit(profile, unarmored, HitZone::Thorax, 0.0).unwrap();
        let edge = resolve_ballistic_hit(profile, unarmored, HitZone::Thorax, 30.0).unwrap();
        assert!((close.health_damage - 40.0).abs() < 1e-5);
        assert!((edge.health_damage - 40.0).abs() < 1e-5);

        let mid = resolve_ballistic_hit(profile, unarmored, HitZone::Thorax, 80.0).unwrap();
        // Halfway between 30m and 130m -> falloff ratio 0.75 -> 40 * 0.75 = 30.0
        assert!((mid.health_damage - 30.0).abs() < 1e-5);

        let far = resolve_ballistic_hit(profile, unarmored, HitZone::Thorax, 500.0).unwrap();
        // Clamped to min_damage_ratio = 0.5 -> 40 * 0.5 = 20.0
        assert!((far.health_damage - 20.0).abs() < 1e-5);
    }

    #[test]
    fn armor_absorbs_thorax_damage_and_breaks_through_to_hp() {
        let profile = rifle_profile();

        // Full armor absorbs 60% of 40 = 24 armor dmg, 16 HP dmg
        let full_armor = VitalState::new(100.0, 50.0);
        let hit1 = resolve_ballistic_hit(profile, full_armor, HitZone::Thorax, 10.0).unwrap();
        assert!((hit1.armor_damage - 24.0).abs() < 1e-5);
        assert!((hit1.health_damage - 16.0).abs() < 1e-5);
        assert!((hit1.next_state.armor - 26.0).abs() < 1e-5);
        assert!((hit1.next_state.health - 84.0).abs() < 1e-5);

        // Low armor (10.0) breaks mid-hit: absorbs 10.0, remaining 30.0 bleeds to HP
        let low_armor = VitalState::new(100.0, 10.0);
        let hit2 = resolve_ballistic_hit(profile, low_armor, HitZone::Armor, 10.0).unwrap();
        assert!((hit2.armor_damage - 10.0).abs() < 1e-5);
        assert!((hit2.health_damage - 30.0).abs() < 1e-5);
        assert_eq!(hit2.next_state.armor, 0.0);
        assert!((hit2.next_state.health - 70.0).abs() < 1e-5);
    }

    #[test]
    fn rejects_non_finite_and_negative_inputs() {
        let profile = rifle_profile();
        let state = VitalState::new(100.0, 50.0);

        assert!(resolve_ballistic_hit(profile, state, HitZone::Thorax, f32::NAN).is_none());
        assert!(resolve_ballistic_hit(profile, state, HitZone::Thorax, f32::INFINITY).is_none());
        assert!(resolve_ballistic_hit(profile, state, HitZone::Thorax, -1.0).is_none());

        let mut bad_profile = profile;
        bad_profile.base_damage = f32::NAN;
        assert!(resolve_ballistic_hit(bad_profile, state, HitZone::Thorax, 10.0).is_none());

        bad_profile.base_damage = -5.0;
        assert!(resolve_ballistic_hit(bad_profile, state, HitZone::Thorax, 10.0).is_none());

        let bad_state = VitalState::new(f32::NAN, 10.0);
        assert!(resolve_ballistic_hit(profile, bad_state, HitZone::Thorax, 10.0).is_none());
    }

    #[test]
    fn lethal_damage_clamps_health_to_zero() {
        let profile = rifle_profile();
        let low_hp = VitalState::new(25.0, 0.0);

        let outcome = resolve_ballistic_hit(profile, low_hp, HitZone::Head, 10.0).unwrap();
        assert!((outcome.health_damage - 25.0).abs() < 1e-5);
        assert_eq!(outcome.next_state.health, 0.0);
        assert!(outcome.is_lethal);
    }

    #[test]
    fn none_hitzone_and_degenerate_range_are_safe() {
        let mut profile = rifle_profile();
        profile.effective_range_m = 50.0;
        profile.max_range_m = 50.0;
        let state = VitalState::new(100.0, 20.0);

        let no_hit = resolve_ballistic_hit(profile, state, HitZone::None, 75.0).unwrap();
        assert_eq!(no_hit.health_damage, 0.0);
        assert_eq!(no_hit.armor_damage, 0.0);
        assert_eq!(no_hit.next_state, state);
        assert!(!no_hit.is_lethal);

        let flat_range = resolve_ballistic_hit(profile, state, HitZone::Limb, 100.0).unwrap();
        assert!((flat_range.health_damage - 30.0).abs() < 1e-5);
    }
}
