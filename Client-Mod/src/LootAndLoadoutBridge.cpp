#include "LootAndLoadoutBridge.hpp"

#ifdef USE_LIVE_DUMPER7_SDK
#include <Unreal/UObjectGlobals.hpp>
#include <Unreal/UObject.hpp>
#include <Unreal/UFunction.hpp>
#else
#include "MockUE5SDK.hpp"
#endif

namespace chornobyl::client {

void LootAndLoadoutBridge::onLootSpawnBatch(const net::S2C_LootSpawnBatchPacket& batch) noexcept {
    const uint16_t count = (batch.itemCount <= net::kLootBatchCapacity)
        ? batch.itemCount
        : static_cast<uint16_t>(net::kLootBatchCapacity);

    for (uint16_t i = 0; i < count; ++i) {
        const net::WorldLootItem& item = batch.items[i];
        if (item.lootInstanceId == 0 || item.lootInstanceId > net::kMaxWorldLootItems) {
            continue;
        }
        ClientLootSlot& slot = lootPool_[item.lootInstanceId - 1];
        slot.data   = item;
        slot.active = (item.isLooted == 0);
        if (slot.active) {
            spawnLootActor(slot);
        }
    }
}

void LootAndLoadoutBridge::onLootStateUpdate(const net::S2C_LootStateUpdatePacket& update) noexcept {
    if (update.lootInstanceId == 0 || update.lootInstanceId > net::kMaxWorldLootItems) {
        return;
    }
    ClientLootSlot& slot = lootPool_[update.lootInstanceId - 1];
    slot.data.isLooted = update.isLooted;
    if (update.isLooted != 0) {
        slot.active = false;
        despawnLootActor(slot);
    }
}

void LootAndLoadoutBridge::onLoadoutSync(const net::S2C_LoadoutSyncPacket& sync) noexcept {
    localLoadout_   = sync.loadout;
    localHealth_    = sync.health;
    localRadiation_ = sync.radiation;
    applyAuthoritativeVitalsToUnreal();
}

uint32_t LootAndLoadoutBridge::findNearestInteractableLoot(const net::Vec3f& playerPos) const noexcept {
    float bestDistSq = net::kLootInteractMaxDistCm * net::kLootInteractMaxDistCm;
    uint32_t bestId  = 0;

    for (const auto& slot : lootPool_) {
        if (!slot.active || slot.data.isLooted != 0) {
            continue;
        }
        const float dx = playerPos.x - slot.data.x;
        const float dy = playerPos.y - slot.data.y;
        const float dz = playerPos.z - slot.data.z;
        const float d2 = dx * dx + dy * dy + dz * dz;
        if (d2 <= bestDistSq) {
            bestDistSq = d2;
            bestId     = slot.data.lootInstanceId;
        }
    }
    return bestId;
}

void LootAndLoadoutBridge::spawnLootActor(ClientLootSlot& slot) noexcept {
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Spawn pickup Blueprint/StaticMeshActor at (slot.data.x, y, z)
    (void)slot;
}

void LootAndLoadoutBridge::despawnLootActor(ClientLootSlot& slot) noexcept {
    if (slot.worldActor == nullptr) {
        return;
    }
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Call K2_DestroyActor UFunction on slot.worldActor
    slot.worldActor = nullptr;
}

void LootAndLoadoutBridge::applyAuthoritativeVitalsToUnreal() noexcept {
    RC::Unreal::UObject* character = RC::Unreal::UObjectGlobals::FindFirstOf(STR("BP_Stalker2Character_C"));
    if (character == nullptr) {
        return;
    }

    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Confirm Health / Radiation / Inventory component property names in CppSDK
    if (auto* healthPtr = character->GetValuePtrByPropertyName<float>(STR("Health"))) {
        *healthPtr = static_cast<float>(localHealth_);
    }
    if (auto* radPtr = character->GetValuePtrByPropertyName<float>(STR("Radiation"))) {
        *radPtr = static_cast<float>(localRadiation_);
    }
}

} // namespace chornobyl::client
