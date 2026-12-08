#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <type_traits>

namespace chernobyl::net {

inline constexpr std::size_t kMaxWorldLootItems      = 2048;
inline constexpr float       kLootInteractMaxDistCm  = 350.0f; // 3.5 meters in UE cm
inline constexpr uint8_t     kSlideStaminaCost       = 18;
inline constexpr uint8_t     kSlideCancelStaminaCost = 12;

/// Player stance and tactical movement bitflags (uint16_t).
enum StanceFlags : uint16_t {
    FLAG_NONE         = 0,
    FLAG_CROUCHING    = 1 << 0,
    FLAG_SPRINTING    = 1 << 1,
    FLAG_SLIDING      = 1 << 2,
    FLAG_SLIDE_CANCEL = 1 << 3,
    FLAG_JUMPING      = 1 << 4,
    FLAG_AIMING_ADS   = 1 << 5,
    FLAG_RELOADING    = 1 << 6,
    FLAG_IN_WATER     = 1 << 7,
    FLAG_GROUNDED     = 1 << 8,
    FLAG_DEAD         = 1 << 9,
};

#pragma pack(push, 1)

/// Compact 3D float vector for world positions (12 bytes, UE centimeters).
struct Vec3f {
    float x = 0.0f;
    float y = 0.0f;
    float z = 0.0f;
};
static_assert(sizeof(Vec3f) == 12);

/// Compact 2D float vector for horizontal zone coordinates (8 bytes, UE centimeters).
struct Vec2f {
    float x = 0.0f;
    float y = 0.0f;
};
static_assert(sizeof(Vec2f) == 8);

/// Quantized 3D velocity vector (6 bytes, cm/s clamped to [-32767, 32767]).
struct Vec3i16 {
    int16_t vx = 0;
    int16_t vy = 0;
    int16_t vz = 0;
};
static_assert(sizeof(Vec3i16) == 6);

/// Fixed-size zero-allocation player loadout & consumables (20 bytes).
struct PlayerLoadout {
    uint16_t                primaryWeaponId   = 0;
    uint16_t                secondaryWeaponId = 0;
    uint16_t                armorId           = 0;
    uint16_t                helmetId          = 0;
    std::array<uint16_t, 3> artifactIds{};
    uint8_t                 medkitCount       = 0;
    uint8_t                 bandageCount      = 0;
    uint16_t                primaryAmmo       = 0;
    uint16_t                secondaryAmmo     = 0;
};
static_assert(sizeof(PlayerLoadout) == 20);
static_assert(std::is_trivially_copyable_v<PlayerLoadout>);
static_assert(std::is_standard_layout_v<PlayerLoadout>);

/// Authoritative world loot item state (21 bytes).
struct WorldLootItem {
    uint32_t lootInstanceId = 0;
    uint16_t itemDefId      = 0;
    uint16_t quantity       = 0;
    float    x              = 0.0f;
    float    y              = 0.0f;
    float    z              = 0.0f;
    uint8_t  isLooted       = 0; // 0 = available, 1 = looted
};
static_assert(sizeof(WorldLootItem) == 21);
static_assert(std::is_trivially_copyable_v<WorldLootItem>);
static_assert(std::is_standard_layout_v<WorldLootItem>);

#pragma pack(pop)

/// Item definition ID ranges for deterministic server-side loadout routing.
enum class ItemCategory : uint8_t {
    Unknown        = 0,
    PrimaryWeapon  = 1, // 100 - 199
    SecondaryWeapon = 2, // 200 - 299
    Armor          = 3, // 300 - 399
    Helmet         = 4, // 400 - 499
    Artifact       = 5, // 500 - 599
    Medkit         = 6, // 600 - 649
    Bandage        = 7, // 650 - 699
    PrimaryAmmo    = 8, // 700 - 749
    SecondaryAmmo  = 9, // 750 - 799
};

[[nodiscard]] constexpr ItemCategory classifyItemDef(uint16_t itemDefId) noexcept {
    if (itemDefId >= 100 && itemDefId < 200) return ItemCategory::PrimaryWeapon;
    if (itemDefId >= 200 && itemDefId < 300) return ItemCategory::SecondaryWeapon;
    if (itemDefId >= 300 && itemDefId < 400) return ItemCategory::Armor;
    if (itemDefId >= 400 && itemDefId < 500) return ItemCategory::Helmet;
    if (itemDefId >= 500 && itemDefId < 600) return ItemCategory::Artifact;
    if (itemDefId >= 600 && itemDefId < 650) return ItemCategory::Medkit;
    if (itemDefId >= 650 && itemDefId < 700) return ItemCategory::Bandage;
    if (itemDefId >= 700 && itemDefId < 750) return ItemCategory::PrimaryAmmo;
    if (itemDefId >= 750 && itemDefId < 800) return ItemCategory::SecondaryAmmo;
    return ItemCategory::Unknown;
}

} // namespace chernobyl::net
