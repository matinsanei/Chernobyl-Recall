#pragma once

#include "LagCompensator.hpp"
#include "LootManager.hpp"
#include "MasterServerPackets.hpp"
#include "NetworkPackets.hpp"
#include "SpatialWorld.hpp"

#include <array>
#include <cstddef>
#include <cstdint>

struct _ENetHost;
struct _ENetPeer;
using ENetHost = _ENetHost;
using ENetPeer = _ENetPeer;

namespace chornobyl::server {

/// Server configuration parameters initialized once at startup.
struct ServerConfig {
    uint16_t port                 = 7777;
    uint32_t tickRateHz           = 60;
    uint32_t handshakeWindowMs    = 30000;
    uint32_t challengeWindowMs    = 3000; // Strict 3-second RTT window for 3-way challenge-response
    float    antiCampRadiusCm     = 500.0f;
    float    antiCampThresholdSec = 45.0f;
    float    antiCampDamagePerSec = 6.0f;
    float    maxSpeedCmPerSec     = 1800.0f;
    uint16_t minPlayersToStart    = 2;
    bool     allowDevLoopback     = true;
    std::array<char, 64> masterHost{};
    bool     enableMasterRegistration = false;

    // -------------------------------------------------------------------------
    // Netcode QoS / anti-abuse tuning
    // -------------------------------------------------------------------------
    uint16_t packetsPerSecPerClient      = 240;  // Authenticated datagram budget
    uint16_t packetBurstPerClient        = 480;
    uint16_t handshakesPerSec            = 1000; // Global pre-auth backstop (per-peer throttled first)
    uint16_t handshakeBurst              = 2000;
    uint16_t preAuthDataPerSec           = 60;   // Non-control traffic from unauthenticated peers
    uint16_t preAuthDataBurst            = 120;
    uint32_t pendingAuthCapacity         = 128;  // Max concurrent pre-auth peers
    uint32_t pendingAuthTimeoutMs        = 5000; // Reap unauthenticated challenges
    uint16_t maxSnapshotEntriesPerBatch  = static_cast<uint16_t>(net::kSnapshotBatchMaxEntries);
    uint16_t maxSnapshotBytesPerTick     = 1000; // Per-observer MTU/budget guard
    uint32_t netStatsIntervalMs          = 2000;
    uint16_t maxSpeedViolationsBeforeKick = 8;
};

/// Pre-allocated per-player simulation state (zero heap allocations).
struct PlayerSlot {
    ENetPeer* peer          = nullptr;
    uint16_t  playerId      = net::kInvalidPlayerId;
    bool      active        = false;
    bool      authenticated = false;
    bool      alive         = true;

    std::array<char, 24> callsign{};
    uint32_t lastInputSeq   = 0;
    uint32_t lastClientTick = 0;

    net::Vec3f   position{};
    net::Vec3i16 velocity{};
    uint16_t     yawQuantized     = 0;
    uint16_t     pitchQuantized   = 0;
    uint16_t     stanceFlags      = net::FLAG_NONE;
    uint8_t      currentStamina   = 100;
    float        staminaFloat     = 100.0f;
    uint8_t      health           = 100;
    uint8_t      radiation        = 0;
    uint8_t      slidePhase       = 0;
    uint16_t     equippedWeaponId = 0;
    net::PlayerLoadout loadout{};

    // Anti-camping tracker
    net::Vec3f campAnchorPos{};
    float      stationarySeconds    = 0.0f;
    float      radiationDamageAccum = 0.0f;
    bool       campingFlagged       = false;

    // 3-Way Challenge-Response Authentication state
    bool                    pendingChallenge      = false;
    std::array<uint8_t, 16> challengeNonce{};
    uint64_t                challengeIssuedMs     = 0;
    uint32_t                pendingClientBuildId  = 0;
    std::array<uint8_t, 32> moduleIntegrityDigest{};

    // Speed-hack sanity check
    uint64_t lastTransformTimeMs = 0;
    uint32_t speedViolations     = 0;

    // -------------------------------------------------------------------------
    // Netcode QoS / telemetry state
    // -------------------------------------------------------------------------
    net::SequenceWindow reliableWindow{}; // C2S_WeaponFire anti-replay
    net::TokenBucket    packetBucket{};
    net::RttEstimator   rtt{};
    uint32_t lastAckedSnapshotSeq      = 0;
    uint32_t lastSentSnapshotSeq       = 0;
    uint32_t clientReportedRttMs       = 0;
    uint16_t clientReportedLossPermille = 0;
    uint32_t lastDamageTick            = 0;
    uint32_t droppedDatagrams          = 0;
    uint32_t snapshotsSent             = 0;
    uint32_t txBytesWindow             = 0;
    uint32_t txBytesPerSec             = 0;
    uint64_t sessionSalt               = 0;
    uint64_t authTimeMs                = 0;
};

/// Pre-authentication staging entry: a challenge is issued and tracked here
/// without consuming a player slot, preventing unauthenticated slot exhaustion.
struct PendingAuthSlot {
    bool                    active             = false;
    ENetPeer*               peer               = nullptr;
    std::array<uint8_t, 16> challengeNonce{};
    std::array<uint8_t, 32> moduleIntegrityDigest{};
    std::array<char, 24>    callsign{};
    uint32_t                clientBuildId      = 0;
    uint64_t                challengeIssuedMs  = 0;
    uint8_t                 failedAttempts     = 0;
    net::TokenBucket        bucket{};     // Handshake control (Hello/AuthResponse)
    net::TokenBucket        dataBucket{}; // Pre-auth data-plane (e.g. stray inputs)
};

/// Authoritative Emission safe-zone state machine.
struct EmissionZoneManager {
    uint8_t            phase            = 0;
    net::EmissionState state            = net::EmissionState::Waiting;
    net::Vec2f         currentCenter{0.0f, 0.0f};
    float              currentRadius    = 200000.0f;
    net::Vec2f         targetCenter{0.0f, 0.0f};
    float              targetRadius     = 100000.0f;
    float              phaseTimerSec    = 30.0f;
    float              phaseDurationSec = 30.0f;
    float              damagePerSec     = 5.0f;

    void reset() noexcept;
    void step(float dtSec) noexcept;
};

/// Authoritative headless ENet server core.
class ServerCore {
public:
    explicit ServerCore(const ServerConfig& config) noexcept;
    ~ServerCore();

    ServerCore(const ServerCore&)            = delete;
    ServerCore& operator=(const ServerCore&) = delete;

    [[nodiscard]] bool initialize();
    void shutdown() noexcept;

    /// Executes one fixed-timestep tick (zero dynamic heap allocations).
    void tick(float dtSec) noexcept;

    [[nodiscard]] uint16_t        activePlayerCount() const noexcept { return activePlayers_; }
    [[nodiscard]] uint16_t        alivePlayerCount() const noexcept { return alivePlayers_; }
    [[nodiscard]] net::MatchState matchState() const noexcept { return matchState_; }
    [[nodiscard]] uint32_t        tickCounter() const noexcept { return tickCounter_; }
    [[nodiscard]] const EmissionZoneManager& emissionZone() const noexcept { return emission_; }
    [[nodiscard]] const LootManager& lootManager() const noexcept { return lootManager_; }
    [[nodiscard]] const SpatialWorld& spatialWorld() const noexcept { return spatialWorld_; }
    [[nodiscard]] const PlayerSlot* getPlayerSlot(uint16_t playerId) const noexcept {
        return (playerId < net::kMaxLobbyPlayers) ? &players_[playerId] : nullptr;
    }

    [[nodiscard]] static uint64_t currentUtcMs() noexcept;

private:
    void pollNetworkEvents() noexcept;
    void handleDisconnect(ENetPeer* peer) noexcept;
    void handleDatagram(ENetPeer* peer, std::span<const std::byte> datagram) noexcept;

    void handleHello(ENetPeer* peer, const net::PacketHeader& header, std::span<const std::byte> datagram) noexcept;
    void handleAuthResponse(ENetPeer* peer, const net::PacketHeader& header, std::span<const std::byte> datagram) noexcept;
    void handleHandshake(ENetPeer* peer, const net::PacketHeader& header, std::span<const std::byte> datagram) noexcept;
    void handleHeartbeat(ENetPeer* peer, const net::PacketHeader& header, std::span<const std::byte> datagram) noexcept;
    void handlePlayerInput(PlayerSlot& player, std::span<const std::byte> datagram, const net::PacketHeader& header) noexcept;
    void handleWeaponFire(PlayerSlot& player, std::span<const std::byte> datagram, const net::PacketHeader& header) noexcept;
    void handleLootInteract(PlayerSlot& player, std::span<const std::byte> datagram, const net::PacketHeader& header) noexcept;
    void handleNetworkPing(PlayerSlot& player, std::span<const std::byte> datagram, const net::PacketHeader& header) noexcept;
    void handleClientAck(PlayerSlot& player, std::span<const std::byte> datagram, const net::PacketHeader& header) noexcept;

    // Pre-auth staging (anti slot-exhaustion / handshake flood)
    [[nodiscard]] PendingAuthSlot* findPendingByPeer(const ENetPeer* peer) noexcept;
    [[nodiscard]] PendingAuthSlot* allocatePending(ENetPeer* peer, uint64_t nowMs) noexcept;
    void expirePendingAuths(uint64_t nowMs) noexcept;
    void clearPending(PendingAuthSlot& pending) noexcept;

    void sendInitialLootToPeer(ENetPeer* peer) noexcept;
    void sendLoadoutSync(const PlayerSlot& player) noexcept;

    void stepMatchLifecycle() noexcept;
    void stepStaminaAndZone(float dtSec) noexcept;
    void broadcastSnapshotBatches(float dtSec) noexcept;
    void sendStateBatchTo(PlayerSlot& observer, std::span<const net::S2C_PlayerStatePacket> entries, uint32_t snapshotSeq) noexcept;
    void sendNetStats(PlayerSlot& player, uint64_t nowMs) noexcept;
    void broadcastEmissionZone() noexcept;
    void broadcastMatchState() noexcept;
    void kickPlayer(PlayerSlot& player, net::DisconnectReason reason) noexcept;

    template <net::WirePacket PayloadT>
    void sendPacket(ENetPeer* peer, net::PacketType type, net::NetworkChannel channel, const PayloadT& payload) noexcept;

    template <net::WirePacket PayloadT>
    void sendPacketRaw(ENetPeer* peer, net::PacketType type, net::NetworkChannel channel, const PayloadT& payload, bool reliable) noexcept;

    template <net::WirePacket PayloadT>
    void broadcastPacket(net::PacketType type, net::NetworkChannel channel, const PayloadT& payload) noexcept;

    [[nodiscard]] PlayerSlot* findPlayerByPeer(const ENetPeer* peer) noexcept;
    [[nodiscard]] PlayerSlot* allocateSlot(ENetPeer* peer) noexcept;
    void releaseSlot(PlayerSlot& slot) noexcept;
    void applyRadiationDamage(PlayerSlot& player, float damage) noexcept;

    // Master server coordination
    void connectToMaster() noexcept;
    void sendMasterRegistration() noexcept;
    void sendMasterHeartbeat() noexcept;
    void handleMasterPacket(std::span<const std::byte> datagram) noexcept;
    void tickMasterClient(float dtSec) noexcept;

    ServerConfig                                  config_{};
    ENetHost*                                     host_     = nullptr;
    bool                                          enetInit_ = false;
    std::array<PlayerSlot, net::kMaxLobbyPlayers> players_{};
    std::array<std::byte, net::kMaxPacketBytes>   txBuffer_{};

    LootManager         lootManager_{};
    SpatialWorld        spatialWorld_{};
    LagCompensator      lagCompensator_{};
    std::array<PlayerHitboxSnapshot, net::kMaxLobbyPlayers> snapshotScratch_{};
    EmissionZoneManager emission_{};
    std::array<uint8_t, 32> serverAuthKey_{};
    bool                usingDevKey_            = false;
    net::MatchState     matchState_             = net::MatchState::Lobby;
    uint16_t            activePlayers_          = 0;
    uint16_t            alivePlayers_           = 0;
    uint32_t            tickCounter_            = 0;
    uint32_t            txSequence_             = 0;
    float               emissionBroadcastAccum_ = 0.0f;

    // Netcode QoS state (fixed capacity, zero-allocation)
    std::array<PendingAuthSlot, 128> pendingAuths_{};
    std::array<float, net::kMaxLobbyPlayers * net::kMaxLobbyPlayers> interestPriority_{};
    net::TokenBucket  handshakeBucket_{};
    net::PrioritySelection batchSelection_{};
    std::array<net::S2C_PlayerStatePacket, net::kSnapshotBatchMaxEntries> batchEntries_{};
    uint32_t snapshotSeq_       = 0;
    uint32_t txBytesWindow_     = 0;
    float    netStatsAccumSec_  = 0.0f;
    float    tickTimeAccumMs_   = 0.0f;
    uint32_t tickTimeSamples_   = 0;
    float    avgTickTimeMs_     = 16.66f;

    // Master server state
    ENetPeer* masterPeer_             = nullptr;
    uint32_t  assignedMasterServerId_ = 0;
    float     masterHeartbeatTimer_   = 0.0f;
    float     masterReconnectTimer_   = 0.0f;
    float     masterRegisterRetryTimer_ = 0.0f;
    bool      masterConnected_        = false;
    bool      masterRegistered_       = false;
};

} // namespace chornobyl::server
