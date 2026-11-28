#include "RemotePlayerManager.hpp"

#include <Unreal/UObjectGlobals.hpp>
#include <Unreal/UObject.hpp>
#include <Unreal/UFunction.hpp>

#include <algorithm>

namespace chornobyl::client {

namespace {

struct UeVector {
    double x;
    double y;
    double z;
};

struct UeRotator {
    double pitch;
    double yaw;
    double roll;
};

} // namespace

void RemotePlayerManager::onPlayerStateReceived(const net::S2C_PlayerStatePacket& state) noexcept {
    if (state.playerId == net::kInvalidPlayerId || state.playerId == localPlayerId_ ||
        state.playerId >= net::kMaxLobbyPlayers)
    {
        return;
    }

    RemotePlayerProxy& proxy = proxies_[state.playerId];
    if (!proxy.active) {
        proxy.active   = true;
        proxy.playerId = state.playerId;
        proxy.prevPos  = state.position;
        proxy.targetPos = state.position;
        spawnProxyActor(proxy);
    } else {
        proxy.prevPos   = proxy.targetPos;
        proxy.targetPos = state.position;
    }

    proxy.targetYawDeg = net::dequantizeYaw(state.yawQuantized);
    proxy.interpAlpha  = 0.0f;
    proxy.stanceFlags  = state.stanceFlags;

    if (proxy.equippedWeaponId != state.equippedWeaponId) {
        proxy.equippedWeaponId = state.equippedWeaponId;
        applyEquippedWeaponMesh(proxy, state.equippedWeaponId);
    }
}

void RemotePlayerManager::tickInterpolation(float dtSec) noexcept {
    constexpr float kSnapshotRateHz = 30.0f;
    for (auto& proxy : proxies_) {
        if (!proxy.active || proxy.actor == nullptr) {
            continue;
        }

        proxy.interpAlpha = std::min(1.0f, proxy.interpAlpha + dtSec * kSnapshotRateHz);
        const float t = proxy.interpAlpha;
        const net::Vec3f lerped{
            proxy.prevPos.x + (proxy.targetPos.x - proxy.prevPos.x) * t,
            proxy.prevPos.y + (proxy.targetPos.y - proxy.prevPos.y) * t,
            proxy.prevPos.z + (proxy.targetPos.z - proxy.prevPos.z) * t,
        };
        applyTransformAndStance(proxy, lerped);
    }
}

void RemotePlayerManager::spawnProxyActor(RemotePlayerProxy& proxy) noexcept {
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Spawn BP_Stalker2Character_C via UWorld::SpawnActor and strip AIController
    // Using UE4SS reflection lookup as placeholder until Dumper-7 CppSDK is generated.
    (void)proxy;
}

void RemotePlayerManager::applyTransformAndStance(RemotePlayerProxy& proxy, const net::Vec3f& pos) noexcept {
    if (proxy.actor == nullptr) {
        return;
    }

    if (auto** rootPtr = proxy.actor->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("RootComponent"))) {
        if (*rootPtr != nullptr) {
            if (auto* loc = (*rootPtr)->GetValuePtrByPropertyName<UeVector>(STR("RelativeLocation"))) {
                loc->x = static_cast<double>(pos.x);
                loc->y = static_cast<double>(pos.y);
                loc->z = static_cast<double>(pos.z);
            }
            if (auto* rot = (*rootPtr)->GetValuePtrByPropertyName<UeRotator>(STR("RelativeRotation"))) {
                rot->yaw = static_cast<double>(proxy.targetYawDeg);
            }
        }
    }

    if (auto** movePtr = proxy.actor->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("CharMoveComp"))) {
        if (*movePtr != nullptr) {
            if (auto* crouched = (*movePtr)->GetValuePtrByPropertyName<bool>(STR("bIsCrouched"))) {
                *crouched = ((proxy.stanceFlags & (net::FLAG_CROUCHING | net::FLAG_SLIDING)) != 0);
            }
        }
    }
}

void RemotePlayerManager::applyEquippedWeaponMesh(RemotePlayerProxy& proxy, uint16_t weaponId) noexcept {
    if (proxy.actor == nullptr) {
        return;
    }
    // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Call weapon equip UFunction or swap SkeletalMeshComponent asset by weaponId
    (void)weaponId;
}

} // namespace chornobyl::client
