#include "MasterServerCore.hpp"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>

namespace chornobyl::master {

namespace {

[[nodiscard]] uint64_t currentUtcMs() noexcept {
    const auto now = std::chrono::system_clock::now().time_since_epoch();
    return static_cast<uint64_t>(std::chrono::duration_cast<std::chrono::milliseconds>(now).count());
}

} // namespace

MasterServerCore::~MasterServerCore() noexcept {
    stop();
    if (host_ != nullptr) {
        enet_host_destroy(host_);
        host_ = nullptr;
    }
}

bool MasterServerCore::initialize(uint16_t listenPort) noexcept {
    if (enet_initialize() != 0) {
        std::fprintf(stderr, "[MasterServer] Failed to initialize ENet.\n");
        return false;
    }

    ENetAddress address{};
    address.host = ENET_HOST_ANY;
    address.port = listenPort;

    // Up to 128 peers (servers + matchmaking clients), 2 channels, no bandwidth limits
    host_ = enet_host_create(&address, 128, 2, 0, 0);
    if (host_ == nullptr) {
        std::fprintf(stderr, "[MasterServer] Failed to create ENet host on port %u.\n", listenPort);
        return false;
    }

    if (const char* envKey = std::getenv("CHORNOBYL_SERVER_KEY")) {
        const std::size_t len = std::min<std::size_t>(std::strlen(envKey), masterAuthKey_.size());
        std::memcpy(masterAuthKey_.data(), envKey, len);
    } else {
        constexpr const char kDevKey[] = "Chornobyl_Local_Dev_Loopback_Key";
        std::memcpy(masterAuthKey_.data(), kDevKey, sizeof(kDevKey) - 1);
    }

    running_.store(true, std::memory_order_relaxed);
    std::printf("[MasterServer] Initialized on UDP 0.0.0.0:%u (Capacity: %zu game servers).\n",
                listenPort, kMaxRegisteredServers);
    return true;
}

void MasterServerCore::stop() noexcept {
    running_.store(false, std::memory_order_relaxed);
}

std::size_t MasterServerCore::activeServerCount() const noexcept {
    std::size_t count = 0;
    for (const auto& s : servers_) {
        if (s.active) {
            ++count;
        }
    }
    return count;
}

void MasterServerCore::run() noexcept {
    if (host_ == nullptr) return;

    auto nextPruneTime = std::chrono::steady_clock::now() + std::chrono::seconds(2);

    while (running_.load(std::memory_order_relaxed)) {
        ENetEvent event{};
        while (enet_host_service(host_, &event, 5) > 0) {
            switch (event.type) {
                case ENET_EVENT_TYPE_CONNECT:
                    break;

                case ENET_EVENT_TYPE_RECEIVE: {
                    const std::span<const std::byte> datagram(
                        reinterpret_cast<const std::byte*>(event.packet->data),
                        event.packet->dataLength
                    );
                    handleDatagram(event.peer, datagram);
                    enet_packet_destroy(event.packet);
                    break;
                }

                case ENET_EVENT_TYPE_DISCONNECT:
                    break;

                default:
                    break;
            }
        }

        const auto now = std::chrono::steady_clock::now();
        if (now >= nextPruneTime) {
            pruneDeadServers(currentUtcMs());
            nextPruneTime = now + std::chrono::seconds(2);
        }
    }

    std::printf("[MasterServer] Service loop stopped cleanly.\n");
}

void MasterServerCore::handleDatagram(ENetPeer* peer, std::span<const std::byte> datagram) noexcept {
    const auto hdr = parseMasterHeader(datagram);
    if (!hdr.has_value()) {
        return;
    }

    switch (hdr->type) {
        case MasterPacketType::ServerRegisterRequest:
            handleServerRegister(peer, *hdr, datagram);
            break;
        case MasterPacketType::ServerHeartbeatRequest:
            handleServerHeartbeat(peer, *hdr, datagram);
            break;
        case MasterPacketType::ClientMatchmakeRequest:
            handleClientMatchmake(peer, *hdr, datagram);
            break;
        default:
            break;
    }
}

void MasterServerCore::handleServerRegister(
    ENetPeer* peer,
    const MasterPacketHeader& hdr,
    std::span<const std::byte> datagram) noexcept
{
    const auto req = parseMasterPayload<ServerRegisterReqPacket>(datagram, hdr);
    if (!req.has_value()) {
        return;
    }

    // Determine peer IP string
    char ipStr[16]{"127.0.0.1"};
    enet_address_get_host_ip(&peer->address, ipStr, sizeof(ipStr));
    // If loopback 0.0.0.0, normalize to 127.0.0.1
    if (std::strcmp(ipStr, "0.0.0.0") == 0) {
        std::snprintf(ipStr, sizeof(ipStr), "127.0.0.1");
    }

    // Find free or matching server slot
    int slot = -1;
    for (std::size_t i = 0; i < servers_.size(); ++i) {
        if (!servers_[i].active) {
            if (slot == -1) slot = static_cast<int>(i);
        } else if (servers_[i].port == req->gamePort && std::strcmp(servers_[i].ip.data(), ipStr) == 0) {
            slot = static_cast<int>(i); // Update existing registration
            break;
        }
    }

    ServerRegisterRespPacket resp{};
    if (slot >= 0) {
        auto& s = servers_[static_cast<std::size_t>(slot)];
        s.serverId = ++nextServerId_;
        std::snprintf(s.ip.data(), s.ip.size(), "%s", ipStr);
        s.port = req->gamePort;
        s.zone = req->zone;
        s.maxPlayers = req->maxPlayers;
        s.currentPlayers = req->currentPlayers;
        s.matchState = req->matchState;
        s.avgTickMs = req->avgTickMs;
        s.lastHeartbeatUtcMs = currentUtcMs();
        s.active = true;
        std::memcpy(s.serverName.data(), req->serverName.data(), s.serverName.size());

        resp.success = 1;
        resp.assignedServerId = s.serverId;
        resp.heartbeatIntervalSec = 2;

        std::printf("[MasterServer] Registered GameServer #%u ('%s') at %s:%u (Zone: %u, Players: %u/%u)\n",
                    s.serverId, s.serverName.data(), s.ip.data(), s.port,
                    static_cast<unsigned>(s.zone), s.currentPlayers, s.maxPlayers);
    } else {
        resp.success = 0;
        std::fprintf(stderr, "[MasterServer] Server registration rejected: pool full.\n");
    }

    const std::size_t bytes = serializeMasterPacket(
        txBuffer_, MasterPacketType::ServerRegisterResponse, ++txSeq_, currentUtcMs(), resp
    );
    if (bytes > 0) {
        ENetPacket* pkt = enet_packet_create(txBuffer_.data(), bytes, ENET_PACKET_FLAG_RELIABLE);
        if (pkt != nullptr) {
            enet_peer_send(peer, 0, pkt);
        }
    }
}

void MasterServerCore::handleServerHeartbeat(
    ENetPeer* peer,
    const MasterPacketHeader& hdr,
    std::span<const std::byte> datagram) noexcept
{
    const auto req = parseMasterPayload<ServerHeartbeatReqPacket>(datagram, hdr);
    if (!req.has_value()) {
        return;
    }

    bool found = false;
    for (auto& s : servers_) {
        if (s.active && s.serverId == req->serverId) {
            s.currentPlayers = req->currentPlayers;
            s.matchState = req->matchState;
            s.avgTickMs = req->avgTickMs;
            s.lastHeartbeatUtcMs = currentUtcMs();
            found = true;
            break;
        }
    }

    ServerHeartbeatRespPacket resp{};
    resp.acknowledged = found ? 1 : 0;
    resp.command = 0; // Continue normal operations

    const std::size_t bytes = serializeMasterPacket(
        txBuffer_, MasterPacketType::ServerHeartbeatResponse, ++txSeq_, currentUtcMs(), resp
    );
    if (bytes > 0) {
        ENetPacket* pkt = enet_packet_create(txBuffer_.data(), bytes, 0); // Unreliable heartbeat ack
        if (pkt != nullptr) {
            enet_peer_send(peer, 0, pkt);
        }
    }
}

void MasterServerCore::handleClientMatchmake(
    ENetPeer* peer,
    const MasterPacketHeader& hdr,
    std::span<const std::byte> datagram) noexcept
{
    const auto req = parseMasterPayload<ClientMatchmakeReqPacket>(datagram, hdr);
    if (!req.has_value()) {
        return;
    }

    ClientMatchmakeRespPacket resp{};

    if (req->protocolBuildHash != net::kProtocolBuildHash) {
        resp.status = MatchmakeStatus::RejectedAuth;
    } else {
    // Cryptographic Session Verification
    const uint64_t nowUtc = currentUtcMs();
    const int64_t timeDelta = static_cast<int64_t>(nowUtc) - static_cast<int64_t>(req->timestampUtcMs);
    constexpr int64_t kMaxTimestampWindowMs = 60000; // 60-second validity window

    if (timeDelta < -5000 || timeDelta > kMaxTimestampWindowMs) {
        resp.status = MatchmakeStatus::RejectedAuth;
    } else {
        const auto expectedHash = net::computeDynamicSessionHash(
            req->timestampUtcMs, req->sessionNonce, req->clientBuildId,
            std::array<uint8_t, 32>{}, masterAuthKey_
        );
        if (!crypto::constantTimeEqual(req->dynamicSessionHash, expectedHash)) {
            resp.status = MatchmakeStatus::RejectedAuth;
        } else {
            // Find best available lobby (greedy fill: choose lobby with highest player count < maxPlayers)
            int bestIdx = -1;
            uint16_t highestCount = 0;

            for (std::size_t i = 0; i < servers_.size(); ++i) {
                const auto& s = servers_[i];
                if (!s.active) continue;
                if (s.matchState != net::MatchState::Lobby) continue;
                if (s.currentPlayers >= s.maxPlayers) continue;

                // Zone filter
                if (req->preferredZone != MapCropZone::Any && s.zone != req->preferredZone) {
                    continue;
                }

                if (bestIdx == -1 || s.currentPlayers >= highestCount) {
                    bestIdx = static_cast<int>(i);
                    highestCount = s.currentPlayers;
                }
            }

            if (bestIdx >= 0) {
                const auto& best = servers_[static_cast<std::size_t>(bestIdx)];
                resp.status = MatchmakeStatus::Success;
                std::snprintf(resp.serverIp.data(), resp.serverIp.size(), "%s", best.ip.data());
                resp.serverPort = best.port;
                resp.matchTicket = ++nextTicketId_;
                resp.zone = best.zone;
                resp.currentLobbyPlayers = best.currentPlayers;

                std::printf("[MasterServer] Matchmaking routed '%s' -> %s:%u (Ticket #%llu, Lobby: %u/%u)\n",
                            req->playerCallsign.data(), resp.serverIp.data(), resp.serverPort,
                            static_cast<unsigned long long>(resp.matchTicket),
                            resp.currentLobbyPlayers, best.maxPlayers);
            } else {
                resp.status = MatchmakeStatus::NoServersAvailable;
                std::printf("[MasterServer] Matchmaking request for '%s': No active lobbies available.\n",
                            req->playerCallsign.data());
            }
        }
    }
    }

    const std::size_t bytes = serializeMasterPacket(
        txBuffer_, MasterPacketType::ClientMatchmakeResponse, ++txSeq_, currentUtcMs(), resp
    );
    if (bytes > 0) {
        ENetPacket* pkt = enet_packet_create(txBuffer_.data(), bytes, ENET_PACKET_FLAG_RELIABLE);
        if (pkt != nullptr) {
            enet_peer_send(peer, 1, pkt);
        }
    }
}

void MasterServerCore::pruneDeadServers(uint64_t nowUtcMs) noexcept {
    for (auto& s : servers_) {
        if (s.active) {
            if (nowUtcMs > s.lastHeartbeatUtcMs && (nowUtcMs - s.lastHeartbeatUtcMs) > kServerHeartbeatTimeoutMs) {
                std::printf("[MasterServer] GameServer #%u (%s:%u) timed out (no heartbeat > 10s). Marking offline.\n",
                            s.serverId, s.ip.data(), s.port);
                s.active = false;
            }
        }
    }
}

} // namespace chornobyl::master
