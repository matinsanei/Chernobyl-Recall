#pragma once

#include "NetworkPackets.hpp"
#include "SnapshotInterpolator.hpp"

#include <array>
#include <cstdint>

namespace RC::Unreal {
class UObject;
}

namespace chernobyl::client {

struct RemotePlayerProxy {
    bool                  active           = false;
    uint16_t              playerId         = net::kInvalidPlayerId;
    RC::Unreal::UObject*  actor            = nullptr;
    SnapshotInterpolator  interpolator{};
    float                 targetYawDeg     = 0.0f;
    float                 targetPitchDeg   = 0.0f;
    uint16_t              stanceFlags      = net::FLAG_NONE;
    uint16_t              equippedWeaponId = 0;
    uint64_t              lastSnapshotMs   = 0;
    float                 observedIntervalMs = 0.0f;
};

/// Manages up to 100 remote proxy BP_Stalker2Character_C actors with 50ms snapshot interpolation.
class RemotePlayerManager {
public:
    void setLocalPlayerId(uint16_t id) noexcept {
        localPlayerId_ = id;
        if (static_cast<std::size_t>(id) < proxies_.size() && proxies_[id].active) {
            // Defensive: never retain a stale proxy for our own player id.
            proxies_[id] = RemotePlayerProxy{};
        }
    }

    /// Ingests an authoritative S2C_PlayerStatePacket on the Unreal Game Thread.
    void onPlayerStateReceived(uint64_t serverTimestampMs, const net::S2C_PlayerStatePacket& state) noexcept;

    /// Smoothly interpolates all active remote proxies every Unreal frame (zero heap allocations).
    void tickInterpolation(uint64_t renderTimeMs) noexcept;

    /// Applies an adaptive jitter buffer (ms) to every proxy interpolator.
    /// Each proxy additionally widens its window to cover its own replication
    /// interval (far entities update at 5–20Hz).
    void setInterpolationDelayMs(uint32_t delayMs) noexcept {
        baseInterpolationDelayMs_ = delayMs;
        for (auto& proxy : proxies_) {
            applyInterpolationDelay(proxy);
        }
    }

private:
    void spawnProxyActor(RemotePlayerProxy& proxy) noexcept;
    void applyTransformAndStance(RemotePlayerProxy& proxy, const net::Vec3f& pos) noexcept;
    void applyEquippedWeaponMesh(RemotePlayerProxy& proxy, uint16_t weaponId) noexcept;
    void applyInterpolationDelay(RemotePlayerProxy& proxy) noexcept;

    std::array<RemotePlayerProxy, net::kMaxLobbyPlayers> proxies_{};
    uint16_t localPlayerId_ = net::kInvalidPlayerId;
    uint32_t baseInterpolationDelayMs_ = 50;
};

} // namespace chernobyl::client
