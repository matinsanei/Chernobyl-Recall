#include "LootManager.hpp"

#include <algorithm>
#include <functional>

namespace chernobyl::server {

namespace {

[[nodiscard]] uint64_t nextRand64(uint64_t& state) noexcept {
    state += 0x9E3779B97F4A7C15ULL;
    uint64_t z = state;
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ULL;
    z = (z ^ (z >> 27)) * 0x94D049BB133111EBULL;
    return z ^ (z >> 31);
}

struct ZoneAnchor {
    float centerX;
    float centerY;
    float baseZ;
    float spreadCm;
};

constexpr std::array<ZoneAnchor, 4> kMapCropAnchors{{
    {  12000.0f,  -8500.0f, 200.0f, 25000.0f }, // Pripyat Central Plaza
    { -18000.0f,  14000.0f, 350.0f, 22000.0f }, // Pripyat Ferris Wheel / Palace
    {  42000.0f, -31000.0f, 180.0f, 30000.0f }, // Duga Radar Array North
    {  36000.0f, -45000.0f, 210.0f, 20000.0f }, // Duga Command Bunker
}};

constexpr std::array<uint16_t, 10> kLootTableIds{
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
};

} // namespace

void LootManager::initializeMapLoot(uint64_t matchSeed, std::size_t activeCount) noexcept {
    activeCount_ = std::min(activeCount, net::kMaxWorldLootItems);
    uint64_t rng = (matchSeed != 0) ? matchSeed : 0x5354414C4B455232ULL;

    for (std::size_t i = 0; i < activeCount_; ++i) {
        const auto& anchor = kMapCropAnchors[i % kMapCropAnchors.size()];
        const uint64_t r1  = nextRand64(rng);
        const uint64_t r2  = nextRand64(rng);
        const uint64_t r3  = nextRand64(rng);

        const float normX = (static_cast<float>(r1 & 0xFFFFU) / 65535.0f) * 2.0f - 1.0f;
        const float normY = (static_cast<float>((r1 >> 16) & 0xFFFFU) / 65535.0f) * 2.0f - 1.0f;
        const uint16_t itemDefId = kLootTableIds[r2 % kLootTableIds.size()];

        uint16_t qty = 1;
        if (itemDefId >= 700) {
            qty = static_cast<uint16_t>(15 + (r3 % 31));
        } else if (itemDefId >= 600) {
            qty = static_cast<uint16_t>(1 + (r3 % 2));
        }

        items_[i] = net::WorldLootItem{
            .lootInstanceId = static_cast<uint32_t>(i + 1),
            .itemDefId      = itemDefId,
            .quantity       = qty,
            .x              = anchor.centerX + normX * anchor.spreadCm,
            .y              = anchor.centerY + normY * anchor.spreadCm,
            .z              = anchor.baseZ,
            .isLooted       = 0,
        };
    }
}

bool LootManager::validateAndPickup(
    uint32_t lootInstanceId,
    const net::Vec3f& playerPos,
    bool playerAlive,
    net::PlayerLoadout& inoutLoadout) noexcept
{
    if (!playerAlive || lootInstanceId == 0 || lootInstanceId > activeCount_) {
        return false;
    }

    net::WorldLootItem& item = items_[lootInstanceId - 1];
    if (item.isLooted != 0) {
        return false;
    }

    const float dx = playerPos.x - item.x;
    const float dy = playerPos.y - item.y;
    const float dz = playerPos.z - item.z;
    const float distSq = dx * dx + dy * dy + dz * dz;
    if (distSq > (net::kLootInteractMaxDistCm * net::kLootInteractMaxDistCm)) {
        return false;
    }

    item.isLooted = 1;
    applyItemToLoadout(item, inoutLoadout);
    return true;
}

bool LootManager::buildSpawnBatch(
    std::size_t startIndex,
    uint16_t batchIndex,
    net::S2C_LootSpawnBatchPacket& outBatch) const noexcept
{
    if (startIndex >= activeCount_) {
        return false;
    }

    const std::size_t remaining = activeCount_ - startIndex;
    const std::size_t count = std::min(remaining, net::kLootBatchCapacity);

    outBatch.batchIndex = batchIndex;
    outBatch.itemCount  = static_cast<uint16_t>(count);
    for (std::size_t i = 0; i < count; ++i) {
        outBatch.items[i] = items_[startIndex + i];
    }
    return true;
}

void LootManager::applyItemToLoadout(const net::WorldLootItem& item, net::PlayerLoadout& loadout) noexcept {
    switch (net::classifyItemDef(item.itemDefId)) {
        case net::ItemCategory::PrimaryWeapon:
            loadout.primaryWeaponId = item.itemDefId;
            break;
        case net::ItemCategory::SecondaryWeapon:
            loadout.secondaryWeaponId = item.itemDefId;
            break;
        case net::ItemCategory::Armor:
            loadout.armorId = item.itemDefId;
            break;
        case net::ItemCategory::Helmet:
            loadout.helmetId = item.itemDefId;
            break;
        case net::ItemCategory::Artifact:
            for (auto& slot : loadout.artifactIds) {
                if (slot == 0) {
                    slot = item.itemDefId;
                    break;
                }
            }
            break;
        case net::ItemCategory::Medkit:
            loadout.medkitCount = static_cast<uint8_t>(std::min<uint16_t>(255, loadout.medkitCount + item.quantity));
            break;
        case net::ItemCategory::Bandage:
            loadout.bandageCount = static_cast<uint8_t>(std::min<uint16_t>(255, loadout.bandageCount + item.quantity));
            break;
        case net::ItemCategory::PrimaryAmmo:
            loadout.primaryAmmo = static_cast<uint16_t>(std::min<uint32_t>(65535, loadout.primaryAmmo + item.quantity));
            break;
        case net::ItemCategory::SecondaryAmmo:
            loadout.secondaryAmmo = static_cast<uint16_t>(std::min<uint32_t>(65535, loadout.secondaryAmmo + item.quantity));
            break;
        case net::ItemCategory::Unknown:
        default:
            break;
    }
}

} // namespace chernobyl::server
