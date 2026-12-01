#pragma once

// /Master-Server/include/MasterServerCore.hpp
// Multi-lobby Master Server and Matchmaker for Chornobyl: Recall.
// Coordinates 10+ concurrent 100-player game servers with zero heap allocations in hot paths.

#include "MasterServerPackets.hpp"

#include <enet/enet.h>

#include <array>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <span>

namespace chornobyl::master {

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
    bool                 active             = false;
    std::array<char, 32> serverName{};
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

    ENetHost* host_ = nullptr;
    std::atomic<bool> running_{false};
    uint32_t nextServerId_ = 1000;
    uint32_t txSeq_ = 0;
    uint64_t nextTicketId_ = 0xABCD0001ULL;

    std::array<GameServerRecord, kMaxRegisteredServers> servers_{};
    std::array<std::byte, net::kMaxPacketBytes> txBuffer_{};
    std::array<uint8_t, 32> masterAuthKey_{};
};

} // namespace chornobyl::master
