//! Deterministic, zero-allocation fixed-capacity STALKER-style artifact belt
//! and passive modifier aggregator.

use core::fmt;

/// Maximum durability/charge in basis points (100.00%).
pub const MAX_DURABILITY_BPS: u16 = 10_000;

/// Minimum allowed resistance modifier in basis points (-100.00%).
pub const MIN_RESIST_BPS: i32 = -10_000;
/// Maximum allowed resistance modifier in basis points (90.00% cap).
pub const MAX_RESIST_BPS: i32 = 9_000;

/// Minimum allowed stamina regeneration modifier in basis points (-50.00%).
pub const MIN_STAMINA_REGEN_BPS: i32 = -5_000;
/// Maximum allowed stamina regeneration modifier in basis points (+150.00%).
pub const MAX_STAMINA_REGEN_BPS: i32 = 15_000;

/// Minimum allowed net radiation emission (x100 rad/s, negative = absorption).
pub const MIN_RAD_EMISSION_X100: i32 = -2_000;
/// Maximum allowed net radiation emission (x100 rad/s).
pub const MAX_RAD_EMISSION_X100: i32 = 5_000;

/// Minimum allowed carry weight bonus in grams.
pub const MIN_CARRY_WEIGHT_GRAMS: i32 = 0;
/// Maximum allowed carry weight bonus in grams (+50 kg).
pub const MAX_CARRY_WEIGHT_GRAMS: i32 = 50_000;

/// Supported STALKER-style artifact archetypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtifactKind {
    Medusa,
    StoneFlower,
    Crystal,
    Soul,
    Flash,
    Bubble,
}

impl ArtifactKind {
    /// Returns the deterministic base passive modifiers at 100% durability.
    #[must_use]
    pub const fn base_modifiers(self) -> BeltModifiers {
        match self {
            Self::Medusa => BeltModifiers {
                rad_resist_bps: 500,
                bleed_resist_bps: 1_200,
                thermal_resist_bps: 0,
                psi_resist_bps: 0,
                stamina_regen_bps: 0,
                rad_emission_per_sec_x100: 150,
                carry_weight_grams: 1_000,
            },
            Self::StoneFlower => BeltModifiers {
                rad_resist_bps: 0,
                bleed_resist_bps: 800,
                thermal_resist_bps: 0,
                psi_resist_bps: 1_500,
                stamina_regen_bps: 0,
                rad_emission_per_sec_x100: 200,
                carry_weight_grams: 0,
            },
            Self::Crystal => BeltModifiers {
                rad_resist_bps: 0,
                bleed_resist_bps: 0,
                thermal_resist_bps: 2_500,
                psi_resist_bps: 0,
                stamina_regen_bps: 0,
                rad_emission_per_sec_x100: 250,
                carry_weight_grams: 0,
            },
            Self::Soul => BeltModifiers {
                rad_resist_bps: 0,
                bleed_resist_bps: 2_500,
                thermal_resist_bps: 0,
                psi_resist_bps: 0,
                stamina_regen_bps: 1_000,
                rad_emission_per_sec_x100: 200,
                carry_weight_grams: 0,
            },
            Self::Flash => BeltModifiers {
                rad_resist_bps: 0,
                bleed_resist_bps: 0,
                thermal_resist_bps: -500,
                psi_resist_bps: 0,
                stamina_regen_bps: 3_500,
                rad_emission_per_sec_x100: 150,
                carry_weight_grams: 2_000,
            },
            Self::Bubble => BeltModifiers {
                rad_resist_bps: 3_000,
                bleed_resist_bps: 0,
                thermal_resist_bps: 0,
                psi_resist_bps: 0,
                stamina_regen_bps: 0,
                rad_emission_per_sec_x100: -400,
                carry_weight_grams: 0,
            },
        }
    }
}

/// Aggregated passive modifiers from all active artifacts on a belt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BeltModifiers {
    pub rad_resist_bps: i32,
    pub bleed_resist_bps: i32,
    pub thermal_resist_bps: i32,
    pub psi_resist_bps: i32,
    pub stamina_regen_bps: i32,
    pub rad_emission_per_sec_x100: i32,
    pub carry_weight_grams: i32,
}

impl BeltModifiers {
    /// Zeroed modifier set.
    pub const ZERO: Self = Self {
        rad_resist_bps: 0,
        bleed_resist_bps: 0,
        thermal_resist_bps: 0,
        psi_resist_bps: 0,
        stamina_regen_bps: 0,
        rad_emission_per_sec_x100: 0,
        carry_weight_grams: 0,
    };
}

/// An artifact instance equipped in a belt slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EquippedArtifact {
    pub kind: ArtifactKind,
    /// Remaining durability/charge in `[0, MAX_DURABILITY_BPS]` basis points.
    pub durability_bps: u16,
}

impl EquippedArtifact {
    /// Creates an equipped artifact, clamping durability to `MAX_DURABILITY_BPS`.
    #[must_use]
    pub const fn new(kind: ArtifactKind, durability_bps: u16) -> Self {
        let clamped = if durability_bps > MAX_DURABILITY_BPS {
            MAX_DURABILITY_BPS
        } else {
            durability_bps
        };
        Self {
            kind,
            durability_bps: clamped,
        }
    }

    /// Creates an equipped artifact at full durability (`10_000` bps).
    #[must_use]
    pub const fn full(kind: ArtifactKind) -> Self {
        Self::new(kind, MAX_DURABILITY_BPS)
    }
}

/// Typed errors returned by [`ArtifactBelt`] operations without panicking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactBeltError {
    SlotOutOfRange { slot: usize, capacity: usize },
    SlotLocked { slot: usize, unlocked: usize },
    InvalidSlotCount { requested: usize, capacity: usize },
    CannotShrinkUnlockedSlots { current: usize, requested: usize },
}

impl fmt::Display for ArtifactBeltError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SlotOutOfRange { slot, capacity } => {
                write!(
                    f,
                    "artifact slot {slot} is out of range (capacity {capacity})"
                )
            }
            Self::SlotLocked { slot, unlocked } => {
                write!(
                    f,
                    "artifact slot {slot} is locked (unlocked slots: {unlocked})"
                )
            }
            Self::InvalidSlotCount {
                requested,
                capacity,
            } => {
                write!(
                    f,
                    "requested unlocked slot count {requested} exceeds capacity {capacity}"
                )
            }
            Self::CannotShrinkUnlockedSlots { current, requested } => {
                write!(
                    f,
                    "cannot shrink unlocked slots from {current} to {requested}"
                )
            }
        }
    }
}

impl std::error::Error for ArtifactBeltError {}

/// Stack-allocated, fixed-capacity STALKER artifact belt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtifactBelt<const MAX_SLOTS: usize> {
    slots: [Option<EquippedArtifact>; MAX_SLOTS],
    unlocked_slots: usize,
}

impl<const MAX_SLOTS: usize> Default for ArtifactBelt<MAX_SLOTS> {
    fn default() -> Self {
        Self {
            slots: [None; MAX_SLOTS],
            unlocked_slots: 0,
        }
    }
}

impl<const MAX_SLOTS: usize> ArtifactBelt<MAX_SLOTS> {
    /// Creates a new empty belt with `unlocked_slots` available for equipping.
    pub fn new(unlocked_slots: usize) -> Result<Self, ArtifactBeltError> {
        if unlocked_slots > MAX_SLOTS {
            return Err(ArtifactBeltError::InvalidSlotCount {
                requested: unlocked_slots,
                capacity: MAX_SLOTS,
            });
        }
        Ok(Self {
            slots: [None; MAX_SLOTS],
            unlocked_slots,
        })
    }

    /// Returns the compile-time maximum slot capacity.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        MAX_SLOTS
    }

    /// Returns the number of currently unlocked slots.
    #[must_use]
    pub const fn unlocked_slots(&self) -> usize {
        self.unlocked_slots
    }

    #[inline]
    fn validate_unlocked_slot(&self, slot: usize) -> Result<(), ArtifactBeltError> {
        if slot >= MAX_SLOTS {
            return Err(ArtifactBeltError::SlotOutOfRange {
                slot,
                capacity: MAX_SLOTS,
            });
        }
        if slot >= self.unlocked_slots {
            return Err(ArtifactBeltError::SlotLocked {
                slot,
                unlocked: self.unlocked_slots,
            });
        }
        Ok(())
    }

    /// Inspects a slot without modifying it.
    pub fn slot(&self, slot: usize) -> Result<Option<EquippedArtifact>, ArtifactBeltError> {
        self.validate_unlocked_slot(slot)?;
        Ok(self.slots.get(slot).copied().flatten())
    }

    /// Equips an artifact into an unlocked slot, returning the previous occupant if any.
    pub fn equip(
        &mut self,
        slot: usize,
        artifact: EquippedArtifact,
    ) -> Result<Option<EquippedArtifact>, ArtifactBeltError> {
        self.validate_unlocked_slot(slot)?;
        let Some(entry) = self.slots.get_mut(slot) else {
            return Err(ArtifactBeltError::SlotOutOfRange {
                slot,
                capacity: MAX_SLOTS,
            });
        };
        Ok(entry.replace(EquippedArtifact::new(
            artifact.kind,
            artifact.durability_bps,
        )))
    }

    /// Unequips and returns the artifact in `slot`, if present.
    pub fn unequip(&mut self, slot: usize) -> Result<Option<EquippedArtifact>, ArtifactBeltError> {
        self.validate_unlocked_slot(slot)?;
        let Some(entry) = self.slots.get_mut(slot) else {
            return Err(ArtifactBeltError::SlotOutOfRange {
                slot,
                capacity: MAX_SLOTS,
            });
        };
        Ok(entry.take())
    }

    /// Swaps the contents of two unlocked slots.
    pub fn swap(&mut self, slot_a: usize, slot_b: usize) -> Result<(), ArtifactBeltError> {
        self.validate_unlocked_slot(slot_a)?;
        self.validate_unlocked_slot(slot_b)?;
        if slot_a != slot_b {
            self.slots.swap(slot_a, slot_b);
        }
        Ok(())
    }

    /// Increases the number of unlocked slots up to `MAX_SLOTS`.
    pub fn unlock_slots(&mut self, new_unlocked: usize) -> Result<usize, ArtifactBeltError> {
        if new_unlocked > MAX_SLOTS {
            return Err(ArtifactBeltError::InvalidSlotCount {
                requested: new_unlocked,
                capacity: MAX_SLOTS,
            });
        }
        if new_unlocked < self.unlocked_slots {
            return Err(ArtifactBeltError::CannotShrinkUnlockedSlots {
                current: self.unlocked_slots,
                requested: new_unlocked,
            });
        }
        self.unlocked_slots = new_unlocked;
        Ok(self.unlocked_slots)
    }

    /// Applies deterministic durability decay (`decay_bps`) to all equipped artifacts.
    pub fn tick_decay(&mut self, decay_bps: u16) {
        for slot in self.slots.iter_mut().take(self.unlocked_slots) {
            if let Some(artifact) = slot.as_mut() {
                artifact.durability_bps = artifact.durability_bps.saturating_sub(decay_bps);
            }
        }
    }

    /// Aggregates passive modifiers from all unlocked slots with saturating math and clamping.
    #[must_use]
    pub fn aggregate_modifiers(&self) -> BeltModifiers {
        let mut rad_resist: i64 = 0;
        let mut bleed_resist: i64 = 0;
        let mut thermal_resist: i64 = 0;
        let mut psi_resist: i64 = 0;
        let mut stamina_regen: i64 = 0;
        let mut rad_emission: i64 = 0;
        let mut carry_weight: i64 = 0;

        let denom = i64::from(MAX_DURABILITY_BPS);

        for slot in self.slots.iter().take(self.unlocked_slots) {
            let Some(equipped) = slot else {
                continue;
            };
            let dur = i64::from(equipped.durability_bps.min(MAX_DURABILITY_BPS));
            if dur == 0 {
                continue;
            }
            let base = equipped.kind.base_modifiers();
            rad_resist = rad_resist.saturating_add((i64::from(base.rad_resist_bps) * dur) / denom);
            bleed_resist =
                bleed_resist.saturating_add((i64::from(base.bleed_resist_bps) * dur) / denom);
            thermal_resist =
                thermal_resist.saturating_add((i64::from(base.thermal_resist_bps) * dur) / denom);
            psi_resist = psi_resist.saturating_add((i64::from(base.psi_resist_bps) * dur) / denom);
            stamina_regen =
                stamina_regen.saturating_add((i64::from(base.stamina_regen_bps) * dur) / denom);
            rad_emission = rad_emission
                .saturating_add((i64::from(base.rad_emission_per_sec_x100) * dur) / denom);
            carry_weight =
                carry_weight.saturating_add((i64::from(base.carry_weight_grams) * dur) / denom);
        }

        BeltModifiers {
            rad_resist_bps: rad_resist.clamp(i64::from(MIN_RESIST_BPS), i64::from(MAX_RESIST_BPS))
                as i32,
            bleed_resist_bps: bleed_resist
                .clamp(i64::from(MIN_RESIST_BPS), i64::from(MAX_RESIST_BPS))
                as i32,
            thermal_resist_bps: thermal_resist
                .clamp(i64::from(MIN_RESIST_BPS), i64::from(MAX_RESIST_BPS))
                as i32,
            psi_resist_bps: psi_resist.clamp(i64::from(MIN_RESIST_BPS), i64::from(MAX_RESIST_BPS))
                as i32,
            stamina_regen_bps: stamina_regen.clamp(
                i64::from(MIN_STAMINA_REGEN_BPS),
                i64::from(MAX_STAMINA_REGEN_BPS),
            ) as i32,
            rad_emission_per_sec_x100: rad_emission.clamp(
                i64::from(MIN_RAD_EMISSION_X100),
                i64::from(MAX_RAD_EMISSION_X100),
            ) as i32,
            carry_weight_grams: carry_weight.clamp(
                i64::from(MIN_CARRY_WEIGHT_GRAMS),
                i64::from(MAX_CARRY_WEIGHT_GRAMS),
            ) as i32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_validates_unlocked_slot_count() {
        let belt = ArtifactBelt::<5>::new(3).expect("3 <= 5 should succeed");
        assert_eq!(belt.capacity(), 5);
        assert_eq!(belt.unlocked_slots(), 3);

        let err = ArtifactBelt::<5>::new(6).expect_err("6 > 5 must fail");
        assert_eq!(
            err,
            ArtifactBeltError::InvalidSlotCount {
                requested: 6,
                capacity: 5
            }
        );
    }

    #[test]
    fn equip_unequip_swap_and_bounds_checks_never_panic() {
        let mut belt = ArtifactBelt::<5>::new(2).unwrap();

        assert_eq!(
            belt.equip(2, EquippedArtifact::full(ArtifactKind::Medusa)),
            Err(ArtifactBeltError::SlotLocked {
                slot: 2,
                unlocked: 2
            })
        );
        assert_eq!(
            belt.equip(5, EquippedArtifact::full(ArtifactKind::Medusa)),
            Err(ArtifactBeltError::SlotOutOfRange {
                slot: 5,
                capacity: 5
            })
        );
        assert_eq!(
            belt.slot(2),
            Err(ArtifactBeltError::SlotLocked {
                slot: 2,
                unlocked: 2
            })
        );
        assert_eq!(
            belt.unequip(99),
            Err(ArtifactBeltError::SlotOutOfRange {
                slot: 99,
                capacity: 5
            })
        );

        let prev = belt
            .equip(0, EquippedArtifact::full(ArtifactKind::Medusa))
            .unwrap();
        assert_eq!(prev, None);
        let prev = belt
            .equip(1, EquippedArtifact::full(ArtifactKind::Bubble))
            .unwrap();
        assert_eq!(prev, None);

        belt.swap(0, 1).unwrap();
        belt.swap(0, 0).unwrap();
        assert_eq!(
            belt.slot(0).unwrap(),
            Some(EquippedArtifact::full(ArtifactKind::Bubble))
        );
        assert_eq!(
            belt.slot(1).unwrap(),
            Some(EquippedArtifact::full(ArtifactKind::Medusa))
        );

        assert_eq!(
            belt.swap(0, 2),
            Err(ArtifactBeltError::SlotLocked {
                slot: 2,
                unlocked: 2
            })
        );
        assert_eq!(
            belt.swap(0, 10),
            Err(ArtifactBeltError::SlotOutOfRange {
                slot: 10,
                capacity: 5
            })
        );

        let removed = belt.unequip(0).unwrap();
        assert_eq!(removed, Some(EquippedArtifact::full(ArtifactKind::Bubble)));
        assert_eq!(belt.slot(0).unwrap(), None);
    }

    #[test]
    fn unlock_slots_expands_and_rejects_shrink_or_overflow() {
        let mut belt = ArtifactBelt::<4>::new(1).unwrap();
        assert_eq!(belt.unlock_slots(3).unwrap(), 3);
        assert_eq!(belt.unlocked_slots(), 3);

        belt.equip(2, EquippedArtifact::full(ArtifactKind::Flash))
            .unwrap();

        assert_eq!(
            belt.unlock_slots(2),
            Err(ArtifactBeltError::CannotShrinkUnlockedSlots {
                current: 3,
                requested: 2
            })
        );
        assert_eq!(
            belt.unlock_slots(5),
            Err(ArtifactBeltError::InvalidSlotCount {
                requested: 5,
                capacity: 4
            })
        );
    }

    #[test]
    fn aggregate_modifiers_clamps_and_zeroes_depleted_artifacts() {
        let mut belt = ArtifactBelt::<5>::new(5).unwrap();
        for i in 0..5 {
            belt.equip(i, EquippedArtifact::full(ArtifactKind::Bubble))
                .unwrap();
        }
        let mods = belt.aggregate_modifiers();
        // 5 * 3_000 = 15_000 -> clamped to MAX_RESIST_BPS (9_000)
        assert_eq!(mods.rad_resist_bps, MAX_RESIST_BPS);
        // 5 * -400 = -2_000 -> within [MIN_RAD_EMISSION_X100, MAX_RAD_EMISSION_X100]
        assert_eq!(mods.rad_emission_per_sec_x100, -2_000);

        // Decay completely to zero durability
        belt.tick_decay(10_000);
        assert_eq!(belt.slot(0).unwrap().unwrap().durability_bps, 0);
        assert_eq!(belt.aggregate_modifiers(), BeltModifiers::ZERO);
    }

    #[test]
    fn partial_durability_scales_deterministically() {
        let mut belt = ArtifactBelt::<2>::new(2).unwrap();
        belt.equip(0, EquippedArtifact::new(ArtifactKind::Crystal, 5_000))
            .unwrap();
        belt.equip(1, EquippedArtifact::new(ArtifactKind::Flash, 10_000))
            .unwrap();

        // Crystal at 50%: thermal +1250, rad +125
        // Flash at 100%: thermal -500, stamina +3500, rad +150, carry +2000
        let mods = belt.aggregate_modifiers();
        assert_eq!(mods.thermal_resist_bps, 750);
        assert_eq!(mods.stamina_regen_bps, 3_500);
        assert_eq!(mods.rad_emission_per_sec_x100, 275);
        assert_eq!(mods.carry_weight_grams, 2_000);
    }
}
