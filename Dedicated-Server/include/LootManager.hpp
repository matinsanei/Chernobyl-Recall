#pragma once

#include "GameTypes.hpp"
#include "NetworkPackets.hpp"
#include "WorldCollision.hpp"

#include <array>
#include <cstddef>
#include <cstdint>
#include <functional>

namespace chernobyl::server {

/// Pre-allocated authoritative world loot pool (zero heap allocations).
class LootManager {
public:
    LootManager() noexcept = default;

    void initializeMapLoot(uint64_t matchSeed, std::size_t activeCount = 240) noexcept;

    /// Snaps all loot Z-coordinates to actual floor/terrain using the spatial world.
    /// Call once after generateTestArena() / loadFromMemory() on startup.
    void snapLootToSurfaces(std::function<float(chernobyl::collision::Vec3f)> snapFn) noexcept;

    [[nodiscard]] bool validateAndPickup(
        uint32_t lootInstanceId,
        const net::Vec3f& playerPos,
        bool playerAlive,
        net::PlayerLoadout& inoutLoadout) noexcept;

    [[nodiscard]] bool buildSpawnBatch(
        std::size_t startIndex,
        uint16_t batchIndex,
        net::S2C_LootSpawnBatchPacket& outBatch) const noexcept;

    [[nodiscard]] std::size_t activeLootCount() const noexcept { return activeCount_; }

private:
    static void applyItemToLoadout(const net::WorldLootItem& item, net::PlayerLoadout& loadout) noexcept;

    std::array<net::WorldLootItem, net::kMaxWorldLootItems> items_{};
    std::size_t activeCount_ = 0;
};

} // namespace chernobyl::server
