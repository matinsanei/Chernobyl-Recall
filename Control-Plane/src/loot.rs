use serde::{Deserialize, Serialize};

/// Maximum number of pre-allocated authoritative world loot items.
pub const MAX_WORLD_LOOT_ITEMS: usize = 2048;

/// Default number of active loot spawns per match.
pub const DEFAULT_ACTIVE_LOOT_COUNT: usize = 240;

/// Maximum interaction distance for loot pickup in UE centimeters (3.5 meters).
pub const LOOT_INTERACT_MAX_DIST_CM: f32 = 350.0;

/// Maximum number of loot items serialized per spawn batch packet.
pub const LOOT_BATCH_CAPACITY: usize = 40;

/// Fallback deterministic match seed when `match_seed == 0` ("STALKER2" in ASCII).
const DEFAULT_MATCH_SEED: u64 = 0x5354_414C_4B45_5232;

/// 3D world position in UE centimeters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3f {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Item definition ID ranges for deterministic server-side loadout routing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ItemCategory {
    #[default]
    Unknown = 0,
    PrimaryWeapon = 1,   // 100 - 199
    SecondaryWeapon = 2, // 200 - 299
    Armor = 3,           // 300 - 399
    Helmet = 4,          // 400 - 499
    Artifact = 5,        // 500 - 599
    Medkit = 6,          // 600 - 649
    Bandage = 7,         // 650 - 699
    PrimaryAmmo = 8,     // 700 - 749
    SecondaryAmmo = 9,   // 750 - 799
}

/// Classifies an item definition ID into its authoritative loadout category.
#[must_use]
pub const fn classify_item_def(item_def_id: u16) -> ItemCategory {
    match item_def_id {
        100..=199 => ItemCategory::PrimaryWeapon,
        200..=299 => ItemCategory::SecondaryWeapon,
        300..=399 => ItemCategory::Armor,
        400..=499 => ItemCategory::Helmet,
        500..=599 => ItemCategory::Artifact,
        600..=649 => ItemCategory::Medkit,
        650..=699 => ItemCategory::Bandage,
        700..=749 => ItemCategory::PrimaryAmmo,
        750..=799 => ItemCategory::SecondaryAmmo,
        _ => ItemCategory::Unknown,
    }
}

/// Fixed-size authoritative player loadout and consumables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerLoadout {
    pub primary_weapon_id: u16,
    pub secondary_weapon_id: u16,
    pub armor_id: u16,
    pub helmet_id: u16,
    pub artifact_ids: [u16; 3],
    pub medkit_count: u8,
    pub bandage_count: u8,
    pub primary_ammo: u16,
    pub secondary_ammo: u16,
}

/// Authoritative world loot item state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorldLootItem {
    pub loot_instance_id: u32,
    pub item_def_id: u16,
    pub quantity: u16,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub is_looted: bool,
}

/// Paginated batch of spawned world loot items for client replication.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LootSpawnBatch {
    pub batch_index: u16,
    pub items: Vec<WorldLootItem>,
}

struct ZoneAnchor {
    center_x: f32,
    center_y: f32,
    base_z: f32,
    spread_cm: f32,
}

const MAP_CROP_ANCHORS: [ZoneAnchor; 4] = [
    ZoneAnchor {
        center_x: 12_000.0,
        center_y: -8_500.0,
        base_z: 200.0,
        spread_cm: 25_000.0,
    }, // Pripyat Central Plaza
    ZoneAnchor {
        center_x: -18_000.0,
        center_y: 14_000.0,
        base_z: 350.0,
        spread_cm: 22_000.0,
    }, // Pripyat Ferris Wheel / Palace
    ZoneAnchor {
        center_x: 42_000.0,
        center_y: -31_000.0,
        base_z: 180.0,
        spread_cm: 30_000.0,
    }, // Duga Radar Array North
    ZoneAnchor {
        center_x: 36_000.0,
        center_y: -45_000.0,
        base_z: 210.0,
        spread_cm: 20_000.0,
    }, // Duga Command Bunker
];

const LOOT_TABLE_IDS: [u16; 10] = [
    101, // Primary: AK-74M
    102, // Primary: AS Val
    201, // Secondary: PMm
    301, // Armor: Sunrise Suit
    401, // Helmet: Sphere M20
    501, // Artifact: Soul
    601, // Medkit
    651, // Bandage
    701, // 5.45x39 Ammo
    751, // 9x18 Ammo
];

#[inline]
fn next_rand64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Authoritative world loot manager matching `Dedicated-Server`'s `LootManager`.
#[derive(Clone, Debug, Default)]
pub struct LootManager {
    items: Vec<WorldLootItem>,
}

impl LootManager {
    /// Creates an empty `LootManager`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            items: Vec::with_capacity(MAX_WORLD_LOOT_ITEMS),
        }
    }

    /// Deterministically populates up to `MAX_WORLD_LOOT_ITEMS` world loot items
    /// from `match_seed` using SplitMix64.
    pub fn initialize_map_loot(&mut self, match_seed: u64, active_count: usize) {
        let count = active_count.min(MAX_WORLD_LOOT_ITEMS);
        self.items.clear();

        let mut rng = if match_seed != 0 {
            match_seed
        } else {
            DEFAULT_MATCH_SEED
        };

        for i in 0..count {
            let anchor = &MAP_CROP_ANCHORS[i % MAP_CROP_ANCHORS.len()];
            let r1 = next_rand64(&mut rng);
            let r2 = next_rand64(&mut rng);
            let r3 = next_rand64(&mut rng);

            let norm_x = (((r1 & 0xFFFF) as f32) / 65_535.0) * 2.0 - 1.0;
            let norm_y = ((((r1 >> 16) & 0xFFFF) as f32) / 65_535.0) * 2.0 - 1.0;
            let item_def_id = LOOT_TABLE_IDS[(r2 as usize) % LOOT_TABLE_IDS.len()];

            let quantity = if item_def_id >= 700 {
                (15 + (r3 % 31)) as u16
            } else if item_def_id >= 600 {
                (1 + (r3 % 2)) as u16
            } else {
                1
            };

            self.items.push(WorldLootItem {
                loot_instance_id: (i + 1) as u32,
                item_def_id,
                quantity,
                x: anchor.center_x + norm_x * anchor.spread_cm,
                y: anchor.center_y + norm_y * anchor.spread_cm,
                z: anchor.base_z,
                is_looted: false,
            });
        }
    }

    /// Snaps all active loot Z-coordinates to terrain/floor surfaces using `snap_fn`.
    pub fn snap_loot_to_surfaces<F>(&mut self, mut snap_fn: F)
    where
        F: FnMut(Vec3f) -> f32,
    {
        for item in &mut self.items {
            let snapped = snap_fn(Vec3f {
                x: item.x,
                y: item.y,
                z: item.z + 50.0,
            });
            item.z = snapped;
        }
    }

    /// Validates player state, item existence, unlooted status, and proximity
    /// (`<= LOOT_INTERACT_MAX_DIST_CM`), then marks the item looted and applies it
    /// to `inout_loadout`.
    pub fn validate_and_pickup(
        &mut self,
        loot_instance_id: u32,
        player_pos: Vec3f,
        player_alive: bool,
        inout_loadout: &mut PlayerLoadout,
    ) -> bool {
        if !player_alive || loot_instance_id == 0 {
            return false;
        }

        let Some(item) = self.items.get_mut((loot_instance_id as usize) - 1) else {
            return false;
        };

        if item.is_looted {
            return false;
        }

        let dx = player_pos.x - item.x;
        let dy = player_pos.y - item.y;
        let dz = player_pos.z - item.z;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if !dist_sq.is_finite() || dist_sq > LOOT_INTERACT_MAX_DIST_CM * LOOT_INTERACT_MAX_DIST_CM {
            return false;
        }

        item.is_looted = true;
        Self::apply_item_to_loadout(item, inout_loadout);
        true
    }

    /// Builds a paginated spawn batch starting at `start_index` (up to `LOOT_BATCH_CAPACITY` items).
    #[must_use]
    pub fn build_spawn_batch(
        &self,
        start_index: usize,
        batch_index: u16,
    ) -> Option<LootSpawnBatch> {
        if start_index >= self.items.len() {
            return None;
        }

        let end = (start_index + LOOT_BATCH_CAPACITY).min(self.items.len());
        Some(LootSpawnBatch {
            batch_index,
            items: self.items[start_index..end].to_vec(),
        })
    }

    /// Returns the number of active loot items in the world.
    #[must_use]
    pub fn active_loot_count(&self) -> usize {
        self.items.len()
    }

    /// Returns a read-only slice of all active loot items.
    #[must_use]
    pub fn items(&self) -> &[WorldLootItem] {
        &self.items
    }

    /// Looks up an active loot item by its 1-based `loot_instance_id`.
    #[must_use]
    pub fn get_item(&self, loot_instance_id: u32) -> Option<&WorldLootItem> {
        if loot_instance_id == 0 {
            return None;
        }
        self.items.get((loot_instance_id as usize) - 1)
    }

    fn apply_item_to_loadout(item: &WorldLootItem, loadout: &mut PlayerLoadout) {
        match classify_item_def(item.item_def_id) {
            ItemCategory::PrimaryWeapon => loadout.primary_weapon_id = item.item_def_id,
            ItemCategory::SecondaryWeapon => loadout.secondary_weapon_id = item.item_def_id,
            ItemCategory::Armor => loadout.armor_id = item.item_def_id,
            ItemCategory::Helmet => loadout.helmet_id = item.item_def_id,
            ItemCategory::Artifact => {
                for slot in &mut loadout.artifact_ids {
                    if *slot == 0 {
                        *slot = item.item_def_id;
                        break;
                    }
                }
            }
            ItemCategory::Medkit => {
                loadout.medkit_count = u16::from(loadout.medkit_count)
                    .saturating_add(item.quantity)
                    .min(u16::from(u8::MAX)) as u8;
            }
            ItemCategory::Bandage => {
                loadout.bandage_count = u16::from(loadout.bandage_count)
                    .saturating_add(item.quantity)
                    .min(u16::from(u8::MAX)) as u8;
            }
            ItemCategory::PrimaryAmmo => {
                loadout.primary_ammo = loadout.primary_ammo.saturating_add(item.quantity);
            }
            ItemCategory::SecondaryAmmo => {
                loadout.secondary_ammo = loadout.secondary_ammo.saturating_add(item.quantity);
            }
            ItemCategory::Unknown => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deterministic_loot_spawning() {
        let mut mgr_a = LootManager::new();
        let mut mgr_b = LootManager::new();
        let mut mgr_other = LootManager::new();

        mgr_a.initialize_map_loot(0xDEAD_BEEF_CAFE_BABE, DEFAULT_ACTIVE_LOOT_COUNT);
        mgr_b.initialize_map_loot(0xDEAD_BEEF_CAFE_BABE, DEFAULT_ACTIVE_LOOT_COUNT);
        mgr_other.initialize_map_loot(0x1234_5678_9ABC_DEF0, DEFAULT_ACTIVE_LOOT_COUNT);

        assert_eq!(mgr_a.active_loot_count(), DEFAULT_ACTIVE_LOOT_COUNT);
        assert_eq!(mgr_a.items(), mgr_b.items());
        assert_ne!(mgr_a.items(), mgr_other.items());

        // Zero seed falls back deterministically to DEFAULT_MATCH_SEED
        let mut mgr_zero = LootManager::new();
        let mut mgr_default = LootManager::new();
        mgr_zero.initialize_map_loot(0, 16);
        mgr_default.initialize_map_loot(DEFAULT_MATCH_SEED, 16);
        assert_eq!(mgr_zero.items(), mgr_default.items());

        // Count is capped at MAX_WORLD_LOOT_ITEMS
        let mut mgr_capped = LootManager::new();
        mgr_capped.initialize_map_loot(42, MAX_WORLD_LOOT_ITEMS + 500);
        assert_eq!(mgr_capped.active_loot_count(), MAX_WORLD_LOOT_ITEMS);
    }

    #[test]
    fn test_pickup_distance_check() {
        let mut mgr = LootManager::new();
        mgr.initialize_map_loot(777, 10);

        let target = *mgr.get_item(1).expect("item 1 must exist");
        let mut loadout = PlayerLoadout::default();

        // Out of range (350.1 cm away on X axis) -> rejected
        let too_far = Vec3f {
            x: target.x + LOOT_INTERACT_MAX_DIST_CM + 0.1,
            y: target.y,
            z: target.z,
        };
        assert!(!mgr.validate_and_pickup(1, too_far, true, &mut loadout));
        assert!(!mgr.get_item(1).unwrap().is_looted);
        assert_eq!(loadout, PlayerLoadout::default());

        // NaN position -> rejected
        let nan_pos = Vec3f {
            x: f32::NAN,
            y: target.y,
            z: target.z,
        };
        assert!(!mgr.validate_and_pickup(1, nan_pos, true, &mut loadout));
        assert!(!mgr.get_item(1).unwrap().is_looted);

        // Exact boundary (350.0 cm away) -> accepted
        let boundary = Vec3f {
            x: target.x + LOOT_INTERACT_MAX_DIST_CM,
            y: target.y,
            z: target.z,
        };
        assert!(mgr.validate_and_pickup(1, boundary, true, &mut loadout));
        assert!(mgr.get_item(1).unwrap().is_looted);
    }

    #[test]
    fn test_double_pickup_prevention() {
        let mut mgr = LootManager::new();
        mgr.initialize_map_loot(999, 10);

        let target = *mgr.get_item(3).expect("item 3 must exist");
        let pos = Vec3f {
            x: target.x,
            y: target.y,
            z: target.z,
        };
        let mut loadout = PlayerLoadout::default();

        assert!(mgr.validate_and_pickup(3, pos, true, &mut loadout));
        let after_first = loadout;
        assert!(mgr.get_item(3).unwrap().is_looted);

        // Second pickup of the same item must fail and leave loadout unchanged
        assert!(!mgr.validate_and_pickup(3, pos, true, &mut loadout));
        assert_eq!(loadout, after_first);
    }

    #[test]
    fn test_invalid_item_id_and_dead_player() {
        let mut mgr = LootManager::new();
        mgr.initialize_map_loot(123, 5);

        let item1 = *mgr.get_item(1).unwrap();
        let pos1 = Vec3f {
            x: item1.x,
            y: item1.y,
            z: item1.z,
        };
        let mut loadout = PlayerLoadout::default();

        // ID 0 is invalid (1-based IDs)
        assert!(!mgr.validate_and_pickup(0, pos1, true, &mut loadout));
        assert!(mgr.get_item(0).is_none());

        // Out-of-bounds ID is invalid
        assert!(!mgr.validate_and_pickup(6, pos1, true, &mut loadout));
        assert!(!mgr.validate_and_pickup(u32::MAX, pos1, true, &mut loadout));

        // Dead player cannot pick up valid in-range item
        assert!(!mgr.validate_and_pickup(1, pos1, false, &mut loadout));
        assert!(!mgr.get_item(1).unwrap().is_looted);
        assert_eq!(loadout, PlayerLoadout::default());
    }

    #[test]
    fn test_loadout_routing_and_saturation() {
        let mut loadout = PlayerLoadout {
            medkit_count: 254,
            primary_ammo: u16::MAX - 5,
            ..PlayerLoadout::default()
        };

        let samples = [
            (101, 1),
            (201, 1),
            (301, 1),
            (401, 1),
            (501, 1),
            (502, 1),
            (503, 1),
            (504, 1), // 4th artifact should be ignored (3 slots max)
            (601, 5), // medkit saturates at 255
            (651, 2),
            (701, 20), // primary ammo saturates at 65535
            (751, 30),
            (999, 1), // unknown ignored
        ];

        for (item_def_id, quantity) in samples {
            let item = WorldLootItem {
                loot_instance_id: 1,
                item_def_id,
                quantity,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                is_looted: false,
            };
            LootManager::apply_item_to_loadout(&item, &mut loadout);
        }

        assert_eq!(loadout.primary_weapon_id, 101);
        assert_eq!(loadout.secondary_weapon_id, 201);
        assert_eq!(loadout.armor_id, 301);
        assert_eq!(loadout.helmet_id, 401);
        assert_eq!(loadout.artifact_ids, [501, 502, 503]);
        assert_eq!(loadout.medkit_count, 255);
        assert_eq!(loadout.bandage_count, 2);
        assert_eq!(loadout.primary_ammo, u16::MAX);
        assert_eq!(loadout.secondary_ammo, 30);
    }

    #[test]
    fn test_snap_to_surfaces_and_spawn_batches() {
        let mut mgr = LootManager::new();
        mgr.initialize_map_loot(555, 85);

        let before_z: Vec<f32> = mgr.items().iter().map(|it| it.z).collect();
        mgr.snap_loot_to_surfaces(|pos| pos.z - 25.0);
        for (item, prev_z) in mgr.items().iter().zip(before_z) {
            // snap_fn received (prev_z + 50.0) and returned (prev_z + 25.0)
            assert!((item.z - (prev_z + 25.0)).abs() < 1e-4);
        }

        let b0 = mgr.build_spawn_batch(0, 0).unwrap();
        assert_eq!(b0.batch_index, 0);
        assert_eq!(b0.items.len(), LOOT_BATCH_CAPACITY);

        let b1 = mgr.build_spawn_batch(40, 1).unwrap();
        assert_eq!(b1.batch_index, 1);
        assert_eq!(b1.items.len(), LOOT_BATCH_CAPACITY);

        let b2 = mgr.build_spawn_batch(80, 2).unwrap();
        assert_eq!(b2.batch_index, 2);
        assert_eq!(b2.items.len(), 5);

        assert!(mgr.build_spawn_batch(85, 3).is_none());
    }
}
