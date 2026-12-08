#pragma once

// /Master-Server/include/MasterServerCore.hpp
// Multi-lobby Master Server and Matchmaker for Chernobyl: Recall.
// Coordinates 10+ concurrent 100-player game servers with zero heap allocations in hot paths.

#include "MasterServerPackets.hpp"
#include "NetcodeQos.hpp"

#include <enet/enet.h>

#include <array>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <span>

namespace chernobyl::master {

struct GameServerRecord {
    uint32_t             serverId           = 0;
    std::array<char, 16> ip{};
    uint16_t             port               = 0;
    MapCropZone          zone               = MapCropZone::Pripyat;
    uint16_t             maxPlayers         = 100;
    uint16_t             currentPlayers     = 0;
    net::MatchState      matchState         = net::MatchState::Lobby;
    float                avgTickMs          = 16.66f;
    uint64_t             lastHeartbeatUtcMs = 0;
    uint64_t             lastRegistrationTimestampMs = 0; // Replay guard
    ENetPeer*            peer               = nullptr; // Bound owner (anti-spoof)
    bool                 active             = false;
    std::array<char, 32> serverName{};
};

/// Per-peer token bucket so a single socket cannot flood registration or
/// matchmaking endpoints. Fixed-capacity, zero-allocation.
struct PeerRateEntry {
    ENetPeer*        peer       = nullptr;
    uint64_t         lastSeenMs = 0;
    net::TokenBucket bucket{};
};

/// Recently accepted registration nonces, so a sniffed registration cannot be
/// replayed from any source address within the freshness window.
struct SeenRegistrationNonce {
    uint64_t nonce  = 0;
    uint64_t seenMs = 0;
};

class MasterServerCore {
public:
    MasterServerCore() noexcept = default;
    ~MasterServerCore() noexcept;

    MasterServerCore(const MasterServerCore&)            = delete;
    MasterServerCore& operator=(const MasterServerCore&) = delete;

    [[nodiscard]] bool initialize(uint16_t listenPort = kDefaultMasterPort) noexcept;
    void run() noexcept;
    void stop() noexcept;

    [[nodiscard]] std::size_t activeServerCount() const noexcept;

private:
    void handleDatagram(ENetPeer* peer, std::span<const std::byte> datagram) noexcept;
    void handleServerRegister(ENetPeer* peer, const MasterPacketHeader& hdr, std::span<const std::byte> datagram) noexcept;
    void handleServerHeartbeat(ENetPeer* peer, const MasterPacketHeader& hdr, std::span<const std::byte> datagram) noexcept;
    void handleClientMatchmake(ENetPeer* peer, const MasterPacketHeader& hdr, std::span<const std::byte> datagram) noexcept;

    void pruneDeadServers(uint64_t nowUtcMs) noexcept;

    [[nodiscard]] bool allowPeer(ENetPeer* peer, uint64_t nowMs, float cost) noexcept;
    void forgetPeer(ENetPeer* peer) noexcept;
    [[nodiscard]] bool registrationNonceReplayed(uint64_t nonce, uint64_t nowMs) const noexcept;
    void rememberRegistrationNonce(uint64_t nonce, uint64_t nowMs) noexcept;

    ENetHost* host_ = nullptr;
    std::atomic<bool> running_{false};
    uint32_t nextServerId_ = 1000;
    uint32_t txSeq_ = 0;
    uint64_t nextTicketId_ = 0xABCD0001ULL;

    std::array<GameServerRecord, kMaxRegisteredServers> servers_{};
    std::array<PeerRateEntry, 256> peerRates_{};
    std::array<SeenRegistrationNonce, 256> seenRegistrationNonces_{};
    std::size_t registrationNonceCursor_ = 0;
    std::array<std::byte, net::kMaxPacketBytes> txBuffer_{};
    std::array<uint8_t, 32> masterAuthKey_{};
    bool usingDevKey_ = false;
};

} // namespace chernobyl::master
