#pragma once

#include "GameTypes.hpp"
#include "NetworkPackets.hpp"

#include <array>
#include <cstddef>
#include <cstdint>

namespace RC::Unreal {
class UObject;
}

namespace chernobyl::client {

struct ClientLootSlot {
    net::WorldLootItem  data{};
    RC::Unreal::UObject* worldActor = nullptr;
    bool                active      = false;
};

/// Bridges server-authoritative world loot spawns, pickup requests, and local loadout/health/radiation.
class LootAndLoadoutBridge {
public:
    void onLootSpawnBatch(const net::S2C_LootSpawnBatchPacket& batch) noexcept;
    void onLootStateUpdate(const net::S2C_LootStateUpdatePacket& update) noexcept;
    void onLoadoutSync(const net::S2C_LoadoutSyncPacket& sync) noexcept;

    /// Finds the nearest unlooted world item within kLootInteractMaxDistCm (350cm).
    /// Returns lootInstanceId or 0 if none in range.
    [[nodiscard]] uint32_t findNearestInteractableLoot(const net::Vec3f& playerPos) const noexcept;

    [[nodiscard]] const net::PlayerLoadout& localLoadout() const noexcept { return localLoadout_; }
    [[nodiscard]] uint8_t localHealth() const noexcept { return localHealth_; }
    [[nodiscard]] uint8_t localRadiation() const noexcept { return localRadiation_; }

private:
    void spawnLootActor(ClientLootSlot& slot) noexcept;
    void despawnLootActor(ClientLootSlot& slot) noexcept;
    void applyAuthoritativeVitalsToUnreal() noexcept;

    std::array<ClientLootSlot, net::kMaxWorldLootItems> lootPool_{};
    net::PlayerLoadout localLoadout_{};
    uint8_t            localHealth_    = 100;
    uint8_t            localRadiation_ = 0;
};

} // namespace chernobyl::client
