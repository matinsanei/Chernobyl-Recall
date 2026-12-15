//! Authoritative stack-allocated player inventory & weapon-slot parity state.
//!
//! Zero-heap-allocation (`Copy`) state machine matching `Shared/GameTypes.hpp`
//! weapon slot and ammo invariants for `Control-Plane` / `LobbyEngine`.

use std::fmt;

/// Fixed number of authoritative weapon slots per player (Primary, Secondary).
pub const MAX_WEAPON_SLOTS: usize = 2;

/// Authoritative ammo pool classification matching `Shared/GameTypes.hpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AmmoType {
    Primary,
    Secondary,
}

/// Deterministic error returned by authoritative inventory & weapon-slot operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InventoryError {
    InvalidSlotIndex { index: usize },
    EmptySlot { index: usize },
    InsufficientAmmo { requested: u16, available: u16 },
    NoReserveAmmo { ammo_type: AmmoType },
    MagazineFull { index: usize },
    ZeroCapacityMagazine,
    InvalidWeaponId,
}

impl fmt::Display for InventoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSlotIndex { index } => {
                write!(
                    f,
                    "invalid weapon slot index {index} (max {MAX_WEAPON_SLOTS})"
                )
            }
            Self::EmptySlot { index } => write!(f, "weapon slot {index} is empty"),
            Self::InsufficientAmmo {
                requested,
                available,
            } => write!(
                f,
                "insufficient magazine ammo: requested {requested}, available {available}"
            ),
            Self::NoReserveAmmo { ammo_type } => {
                write!(f, "no reserve ammo remaining for {ammo_type:?}")
            }
            Self::MagazineFull { index } => {
                write!(f, "weapon slot {index} magazine is already full")
            }
            Self::ZeroCapacityMagazine => write!(f, "weapon magazine capacity must be > 0"),
            Self::InvalidWeaponId => write!(f, "weapon_id must be non-zero"),
        }
    }
}

impl std::error::Error for InventoryError {}

/// Fixed-size, `Copy` state for a single weapon slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WeaponSlotState {
    pub weapon_id: u16,
    pub ammo_type: Option<AmmoType>,
    pub mag_ammo: u16,
    pub mag_capacity: u16,
}

impl WeaponSlotState {
    /// Returns an unoccupied weapon slot.
    pub const fn empty() -> Self {
        Self {
            weapon_id: 0,
            ammo_type: None,
            mag_ammo: 0,
            mag_capacity: 0,
        }
    }

    /// Constructs a validated weapon slot, clamping `mag_ammo` to `mag_capacity`.
    pub const fn new(
        weapon_id: u16,
        ammo_type: AmmoType,
        mag_ammo: u16,
        mag_capacity: u16,
    ) -> Result<Self, InventoryError> {
        if weapon_id == 0 {
            return Err(InventoryError::InvalidWeaponId);
        }
        if mag_capacity == 0 {
            return Err(InventoryError::ZeroCapacityMagazine);
        }
        let clamped_mag = if mag_ammo > mag_capacity {
            mag_capacity
        } else {
            mag_ammo
        };
        Ok(Self {
            weapon_id,
            ammo_type: Some(ammo_type),
            mag_ammo: clamped_mag,
            mag_capacity,
        })
    }

    /// Returns `true` if a weapon is equipped in this slot.
    pub const fn is_occupied(&self) -> bool {
        self.weapon_id != 0
    }
}

/// Stack-allocated, `Copy`, zero-heap-allocation authoritative player inventory state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryState {
    pub slots: [WeaponSlotState; MAX_WEAPON_SLOTS],
    pub active_slot: usize,
    pub primary_reserve_ammo: u16,
    pub secondary_reserve_ammo: u16,
}

impl Default for InventoryState {
    fn default() -> Self {
        Self::new()
    }
}

impl InventoryState {
    /// Creates an empty inventory with active slot `0` and zero reserve ammo.
    pub const fn new() -> Self {
        Self {
            slots: [WeaponSlotState::empty(); MAX_WEAPON_SLOTS],
            active_slot: 0,
            primary_reserve_ammo: 0,
            secondary_reserve_ammo: 0,
        }
    }

    /// Returns a reference to the weapon slot at `index`.
    pub fn slot(&self, index: usize) -> Result<&WeaponSlotState, InventoryError> {
        self.slots
            .get(index)
            .ok_or(InventoryError::InvalidSlotIndex { index })
    }

    /// Returns the currently active weapon if its slot is occupied.
    pub fn active_weapon(&self) -> Option<&WeaponSlotState> {
        self.slots.get(self.active_slot).filter(|s| s.is_occupied())
    }

    /// Equips `weapon` into `index`, returning the previously equipped weapon if any.
    pub fn equip_slot(
        &mut self,
        index: usize,
        mut weapon: WeaponSlotState,
    ) -> Result<Option<WeaponSlotState>, InventoryError> {
        if index >= MAX_WEAPON_SLOTS {
            return Err(InventoryError::InvalidSlotIndex { index });
        }
        if !weapon.is_occupied() || weapon.ammo_type.is_none() {
            return Err(InventoryError::InvalidWeaponId);
        }
        if weapon.mag_capacity == 0 {
            return Err(InventoryError::ZeroCapacityMagazine);
        }
        weapon.mag_ammo = weapon.mag_ammo.min(weapon.mag_capacity);

        let previous = std::mem::replace(&mut self.slots[index], weapon);
        Ok(previous.is_occupied().then_some(previous))
    }

    /// Switches the active weapon slot to `index` if valid and occupied.
    pub fn switch_active_slot(&mut self, index: usize) -> Result<(), InventoryError> {
        let slot = self.slot(index)?;
        if !slot.is_occupied() {
            return Err(InventoryError::EmptySlot { index });
        }
        self.active_slot = index;
        Ok(())
    }

    /// Consumes `rounds` from the active weapon's magazine without underflow.
    pub fn consume_active_ammo(&mut self, rounds: u16) -> Result<u16, InventoryError> {
        let index = self.active_slot;
        let slot = self
            .slots
            .get_mut(index)
            .ok_or(InventoryError::InvalidSlotIndex { index })?;
        if !slot.is_occupied() {
            return Err(InventoryError::EmptySlot { index });
        }
        let remaining =
            slot.mag_ammo
                .checked_sub(rounds)
                .ok_or(InventoryError::InsufficientAmmo {
                    requested: rounds,
                    available: slot.mag_ammo,
                })?;
        slot.mag_ammo = remaining;
        Ok(remaining)
    }

    /// Adds `amount` to the specified reserve ammo pool, saturating at `u16::MAX`.
    pub fn add_reserve_ammo(&mut self, ammo_type: AmmoType, amount: u16) -> u16 {
        let pool = self.reserve_pool_mut(ammo_type);
        *pool = pool.saturating_add(amount);
        *pool
    }

    /// Returns the current reserve ammo count for `ammo_type`.
    pub const fn reserve_ammo(&self, ammo_type: AmmoType) -> u16 {
        match ammo_type {
            AmmoType::Primary => self.primary_reserve_ammo,
            AmmoType::Secondary => self.secondary_reserve_ammo,
        }
    }

    /// Reloads the active weapon from its matching reserve pool, clamping to both
    /// remaining magazine capacity and available reserve ammo.
    pub fn reload_active(&mut self) -> Result<u16, InventoryError> {
        let index = self.active_slot;
        let slot = self
            .slots
            .get(index)
            .ok_or(InventoryError::InvalidSlotIndex { index })?;
        if !slot.is_occupied() {
            return Err(InventoryError::EmptySlot { index });
        }
        let ammo_type = slot.ammo_type.ok_or(InventoryError::EmptySlot { index })?;
        if slot.mag_ammo >= slot.mag_capacity {
            return Err(InventoryError::MagazineFull { index });
        }

        let needed = slot.mag_capacity - slot.mag_ammo;
        let reserve = self.reserve_ammo(ammo_type);
        if reserve == 0 {
            return Err(InventoryError::NoReserveAmmo { ammo_type });
        }

        let loaded = needed.min(reserve);
        *self.reserve_pool_mut(ammo_type) -= loaded;
        self.slots[index].mag_ammo += loaded;
        Ok(loaded)
    }

    /// Drops and clears the weapon at `index`, falling back to another occupied
    /// slot if the dropped slot was active.
    pub fn drop_slot(&mut self, index: usize) -> Result<Option<WeaponSlotState>, InventoryError> {
        if index >= MAX_WEAPON_SLOTS {
            return Err(InventoryError::InvalidSlotIndex { index });
        }
        let previous = std::mem::replace(&mut self.slots[index], WeaponSlotState::empty());
        if self.active_slot == index {
            self.active_slot = self
                .slots
                .iter()
                .position(WeaponSlotState::is_occupied)
                .unwrap_or(0);
        }
        Ok(previous.is_occupied().then_some(previous))
    }

    /// Resets all weapon slots, active slot index, and reserve ammo pools.
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    fn reserve_pool_mut(&mut self, ammo_type: AmmoType) -> &mut u16 {
        match ammo_type {
            AmmoType::Primary => &mut self.primary_reserve_ammo,
            AmmoType::Secondary => &mut self.secondary_reserve_ammo,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_copy<T: Copy>() {}

    #[test]
    fn types_are_copy_and_stack_allocated() {
        assert_copy::<AmmoType>();
        assert_copy::<InventoryError>();
        assert_copy::<WeaponSlotState>();
        assert_copy::<InventoryState>();
    }

    #[test]
    fn weapon_slot_validation_and_mag_clamping() {
        assert_eq!(
            WeaponSlotState::new(0, AmmoType::Primary, 10, 30),
            Err(InventoryError::InvalidWeaponId)
        );
        assert_eq!(
            WeaponSlotState::new(101, AmmoType::Primary, 0, 0),
            Err(InventoryError::ZeroCapacityMagazine)
        );
        let clamped = WeaponSlotState::new(101, AmmoType::Primary, 99, 30).unwrap();
        assert_eq!(clamped.mag_ammo, 30);
        assert_eq!(clamped.mag_capacity, 30);
    }

    #[test]
    fn invalid_slot_index_is_rejected() {
        let mut inv = InventoryState::new();
        let rifle = WeaponSlotState::new(101, AmmoType::Primary, 30, 30).unwrap();

        assert_eq!(
            inv.slot(MAX_WEAPON_SLOTS),
            Err(InventoryError::InvalidSlotIndex {
                index: MAX_WEAPON_SLOTS
            })
        );
        assert_eq!(
            inv.equip_slot(MAX_WEAPON_SLOTS, rifle),
            Err(InventoryError::InvalidSlotIndex {
                index: MAX_WEAPON_SLOTS
            })
        );
        assert_eq!(
            inv.switch_active_slot(MAX_WEAPON_SLOTS),
            Err(InventoryError::InvalidSlotIndex {
                index: MAX_WEAPON_SLOTS
            })
        );
        assert_eq!(
            inv.drop_slot(MAX_WEAPON_SLOTS + 5),
            Err(InventoryError::InvalidSlotIndex {
                index: MAX_WEAPON_SLOTS + 5
            })
        );
    }

    #[test]
    fn ammo_consumption_underflow_guard() {
        let mut inv = InventoryState::new();
        assert_eq!(
            inv.consume_active_ammo(1),
            Err(InventoryError::EmptySlot { index: 0 })
        );

        let pistol = WeaponSlotState::new(201, AmmoType::Secondary, 2, 12).unwrap();
        inv.equip_slot(0, pistol).unwrap();

        assert_eq!(inv.consume_active_ammo(1), Ok(1));
        assert_eq!(
            inv.consume_active_ammo(2),
            Err(InventoryError::InsufficientAmmo {
                requested: 2,
                available: 1
            })
        );
        // Magazine ammo must remain unchanged after failed consumption.
        assert_eq!(inv.active_weapon().unwrap().mag_ammo, 1);
        assert_eq!(inv.consume_active_ammo(1), Ok(0));
        assert_eq!(
            inv.consume_active_ammo(1),
            Err(InventoryError::InsufficientAmmo {
                requested: 1,
                available: 0
            })
        );
    }

    #[test]
    fn reload_clamps_to_magazine_capacity_and_reserve() {
        let mut inv = InventoryState::new();
        let rifle = WeaponSlotState::new(105, AmmoType::Primary, 10, 30).unwrap();
        inv.equip_slot(0, rifle).unwrap();
        inv.add_reserve_ammo(AmmoType::Primary, 12);

        // Reserve (12) < needed (20): loads 12, reserve drops to 0.
        assert_eq!(inv.reload_active(), Ok(12));
        assert_eq!(inv.active_weapon().unwrap().mag_ammo, 22);
        assert_eq!(inv.reserve_ammo(AmmoType::Primary), 0);

        // No reserve left -> error.
        assert_eq!(
            inv.reload_active(),
            Err(InventoryError::NoReserveAmmo {
                ammo_type: AmmoType::Primary
            })
        );

        // Add plenty of reserve; reload clamps to capacity (8 needed out of 50).
        inv.add_reserve_ammo(AmmoType::Primary, 50);
        assert_eq!(inv.reload_active(), Ok(8));
        assert_eq!(inv.active_weapon().unwrap().mag_ammo, 30);
        assert_eq!(inv.reserve_ammo(AmmoType::Primary), 42);

        // Already full -> MagazineFull.
        assert_eq!(
            inv.reload_active(),
            Err(InventoryError::MagazineFull { index: 0 })
        );
    }

    #[test]
    fn reserve_ammo_add_saturates_without_overflow() {
        let mut inv = InventoryState::new();
        assert_eq!(
            inv.add_reserve_ammo(AmmoType::Secondary, u16::MAX - 5),
            u16::MAX - 5
        );
        assert_eq!(inv.add_reserve_ammo(AmmoType::Secondary, 100), u16::MAX);
        assert_eq!(inv.reserve_ammo(AmmoType::Secondary), u16::MAX);
    }

    #[test]
    fn active_slot_switching_and_empty_slot_guard() {
        let mut inv = InventoryState::new();
        let rifle = WeaponSlotState::new(101, AmmoType::Primary, 30, 30).unwrap();
        let pistol = WeaponSlotState::new(201, AmmoType::Secondary, 12, 12).unwrap();

        inv.equip_slot(0, rifle).unwrap();
        // Slot 1 is still empty.
        assert_eq!(
            inv.switch_active_slot(1),
            Err(InventoryError::EmptySlot { index: 1 })
        );
        assert_eq!(inv.active_slot, 0);

        inv.equip_slot(1, pistol).unwrap();
        assert_eq!(inv.switch_active_slot(1), Ok(()));
        assert_eq!(inv.active_slot, 1);
        assert_eq!(inv.active_weapon().unwrap().weapon_id, 201);
    }

    #[test]
    fn drop_and_clear_reset_invariants() {
        let mut inv = InventoryState::new();
        let rifle = WeaponSlotState::new(101, AmmoType::Primary, 25, 30).unwrap();
        let pistol = WeaponSlotState::new(201, AmmoType::Secondary, 8, 12).unwrap();

        inv.equip_slot(0, rifle).unwrap();
        inv.equip_slot(1, pistol).unwrap();
        inv.add_reserve_ammo(AmmoType::Primary, 60);
        inv.add_reserve_ammo(AmmoType::Secondary, 24);
        inv.switch_active_slot(1).unwrap();

        // Drop active slot 1 -> returns pistol, slot 1 becomes empty, active falls back to occupied slot 0.
        let dropped = inv.drop_slot(1).unwrap();
        assert_eq!(dropped, Some(pistol));
        assert!(!inv.slot(1).unwrap().is_occupied());
        assert_eq!(inv.active_slot, 0);
        assert_eq!(inv.active_weapon().unwrap().weapon_id, 101);

        // Dropping an already-empty slot returns Ok(None).
        assert_eq!(inv.drop_slot(1), Ok(None));

        // Clear resets all slots, active_slot, and reserve ammo.
        inv.clear();
        assert_eq!(inv, InventoryState::new());
    }

    #[test]
    fn equip_slot_rejects_occupied_weapon_without_ammo_type() {
        let mut inv = InventoryState::new();
        let rifle = WeaponSlotState::new(105, AmmoType::Primary, 25, 30).unwrap();
        inv.equip_slot(0, rifle).unwrap();

        let invalid_weapon = WeaponSlotState {
            weapon_id: 101,
            ammo_type: None,
            mag_ammo: 0,
            mag_capacity: 30,
        };
        assert!(inv.equip_slot(0, invalid_weapon).is_err());
        assert_eq!(inv.slot(0), Ok(&rifle));
    }
}
