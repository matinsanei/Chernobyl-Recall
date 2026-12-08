#include "MasterServerCore.hpp"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>

namespace chernobyl::master {

namespace {

[[nodiscard]] uint64_t currentUtcMs() noexcept {
    const auto now = std::chrono::system_clock::now().time_since_epoch();
    return static_cast<uint64_t>(std::chrono::duration_cast<std::chrono::milliseconds>(now).count());
}

[[nodiscard]] bool isLoopbackPeer(const ENetPeer* peer) noexcept {
    if (peer == nullptr) {
        return false;
    }
    char ip[64]{};
    if (enet_address_get_host_ip(&peer->address, ip, sizeof(ip)) != 0) {
        return false;
    }
    return std::strcmp(ip, "127.0.0.1") == 0 || std::strcmp(ip, "::1") == 0;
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

    if (const char* envKey = std::getenv("CHERNOBYL_SERVER_KEY")) {
        const std::size_t len = std::min<std::size_t>(std::strlen(envKey), masterAuthKey_.size());
        std::memcpy(masterAuthKey_.data(), envKey, len);
    } else {
        constexpr const char kDevKey[] = "Chernobyl_Local_Dev_Loopback_Key";
        std::memcpy(masterAuthKey_.data(), kDevKey, sizeof(kDevKey) - 1);
        usingDevKey_ = true;
        std::fprintf(stderr,
                     "[MasterServer] WARNING: CHERNOBYL_SERVER_KEY unset; dev key accepted from loopback only.\n");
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
                    for (auto& s : servers_) {
                        if (s.peer == event.peer) {
                            if (s.active) {
                                std::printf("[MasterServer] GameServer #%u (%s:%u) disconnected.\n",
                                            s.serverId, s.ip.data(), s.port);
                            }
                            s.active = false;
                            s.peer   = nullptr; // Clear even for pruned records
                        }
                    }
                    forgetPeer(event.peer);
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
    const uint64_t nowMs = currentUtcMs();
    if (!allowPeer(peer, nowMs, 4.0f)) {
        return; // Registration flood suppressed
    }

    auto req = parseMasterPayload<ServerRegisterReqPacket>(datagram, hdr);
    if (!req.has_value()) {
        return;
    }
    // Fixed-size wire strings are not NUL-terminated; all logging below uses
    // bounded precision (%.32s), and the HMAC is verified over the raw bytes.

    ServerRegisterRespPacket resp{};

    // Reject replayed/stale registrations outside the signed time window.
    const int64_t timeDelta = static_cast<int64_t>(nowMs) - static_cast<int64_t>(req->timestampUtcMs);
    if (usingDevKey_ && !isLoopbackPeer(peer)) {
        std::fprintf(stderr,
                     "[MasterServer] Registration from %.32s rejected: dev key is loopback-only.\n",
                     req->serverName.data());
    } else if (timeDelta < -5000 || timeDelta > static_cast<int64_t>(kServerRegistrationWindowMs)) {
        std::fprintf(stderr, "[MasterServer] Registration from %.32s rejected: stale timestamp.\n",
                     req->serverName.data());
    } else {
        const auto expectedProof = computeServerRegistrationProof(
            req->serverName, req->gamePort, req->zone,
            req->maxPlayers, req->currentPlayers, req->matchState, req->avgTickMs,
            req->registrationNonce, req->timestampUtcMs, masterAuthKey_);
        if (!chernobyl::crypto::constantTimeEqual(req->authDigest, expectedProof)) {
            std::fprintf(stderr, "[MasterServer] Registration from %.32s rejected: bad HMAC proof.\n",
                         req->serverName.data());
        } else if (req->registrationNonce == 0 ||
                   registrationNonceReplayed(req->registrationNonce, nowMs)) {
            // A sniffed registration replayed from any source address is rejected.
            std::fprintf(stderr,
                         "[MasterServer] Registration from %.32s rejected: replayed nonce.\n",
                         req->serverName.data());
        } else {
            char ipStr[16]{"127.0.0.1"};
            enet_address_get_host_ip(&peer->address, ipStr, sizeof(ipStr));
            if (std::strcmp(ipStr, "0.0.0.0") == 0) {
                std::snprintf(ipStr, sizeof(ipStr), "127.0.0.1");
            }

            // Reuse this endpoint's prior record (active OR pruned) for a stable
            // serverId, else claim an inactive slot (fresh identity).
            int slot = -1;
            bool existing = false;
            for (std::size_t i = 0; i < servers_.size(); ++i) {
                if (servers_[i].port == req->gamePort &&
                    std::strcmp(servers_[i].ip.data(), ipStr) == 0 &&
                    (servers_[i].active || servers_[i].serverId != 0)) {
                    slot = static_cast<int>(i);
                    existing = true;
                    break;
                }
            }
            if (slot < 0) {
                for (std::size_t i = 0; i < servers_.size(); ++i) {
                    if (!servers_[i].active && servers_[i].serverId == 0) {
                        slot = static_cast<int>(i);
                        break;
                    }
                }
            }
            if (slot < 0) {
                for (std::size_t i = 0; i < servers_.size(); ++i) {
                    if (!servers_[i].active) {
                        slot = static_cast<int>(i);
                        break;
                    }
                }
            }

            if (slot >= 0) {
                auto& s = servers_[static_cast<std::size_t>(slot)];

                // Replay guard: same endpoint must present a strictly newer signed
                // timestamp. A sniffed registration cannot be replayed within the
                // 60s freshness window.
                if (existing && req->timestampUtcMs <= s.lastRegistrationTimestampMs) {
                    std::fprintf(stderr,
                                 "[MasterServer] Replayed/stale registration for %s:%u rejected.\n",
                                 s.ip.data(), s.port);
                } else {
                    if (!existing) {
                        s.serverId = 0; // Never inherit a departed server's identity
                    }
                    if (s.serverId == 0) {
                        s.serverId = ++nextServerId_; // Stable identity across re-registrations
                    }
                    std::snprintf(s.ip.data(), s.ip.size(), "%s", ipStr);
                    s.port            = req->gamePort;
                    s.zone            = req->zone;
                    s.maxPlayers      = req->maxPlayers;
                    s.currentPlayers  = req->currentPlayers;
                    s.matchState      = req->matchState;
                    s.avgTickMs       = req->avgTickMs;
                    s.lastHeartbeatUtcMs = nowMs;
                    s.lastRegistrationTimestampMs = req->timestampUtcMs;
                    s.peer            = peer; // Bind heartbeats to this exact connection
                    s.active          = true;
                    std::snprintf(s.serverName.data(), s.serverName.size(), "%.*s",
                                  static_cast<int>(s.serverName.size()) - 1, req->serverName.data());

                    resp.success              = 1;
                    resp.assignedServerId     = s.serverId;
                    resp.heartbeatIntervalSec = 2;
                    rememberRegistrationNonce(req->registrationNonce, nowMs);

                    std::printf("[MasterServer] %s GameServer #%u ('%.32s') at %s:%u (Zone: %u, Players: %u/%u)\n",
                                existing ? "Re-registered" : "Registered",
                                s.serverId, s.serverName.data(), s.ip.data(), s.port,
                                static_cast<unsigned>(s.zone), s.currentPlayers, s.maxPlayers);
                }
            } else {
                resp.success = 0;
                std::fprintf(stderr, "[MasterServer] Server registration rejected: pool full.\n");
            }
        }
    }

    const std::size_t bytes = serializeMasterPacket(
        txBuffer_, MasterPacketType::ServerRegisterResponse, ++txSeq_, nowMs, resp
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

    const uint64_t nowMs = currentUtcMs();
    if (!allowPeer(peer, nowMs, 0.5f)) {
        return;
    }

    bool found = false;
    for (auto& s : servers_) {
        // Anti-spoof: only the connection that registered this serverId may heartbeat it.
        if (s.active && s.serverId == req->serverId && s.peer == peer) {
            s.currentPlayers = req->currentPlayers;
            s.matchState = req->matchState;
            s.avgTickMs = req->avgTickMs;
            s.lastHeartbeatUtcMs = nowMs;
            found = true;
            break;
        }
    }

    // Note: pruned records deliberately drop their ENetPeer* binding, so a recycled
    // pointer can never re-activate a stale listing. The owning game server
    // re-registers (fresh signed timestamp) when it sees acknowledged=0.

    ServerHeartbeatRespPacket resp{};
    resp.acknowledged = found ? 1 : 0;
    resp.command = 0; // Continue normal operations

    const std::size_t bytes = serializeMasterPacket(
        txBuffer_, MasterPacketType::ServerHeartbeatResponse, ++txSeq_, nowMs, resp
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
    auto req = parseMasterPayload<ClientMatchmakeReqPacket>(datagram, hdr);
    if (!req.has_value()) {
        return;
    }
    req->playerCallsign.back() = '\0'; // Wire field may be non-NUL-terminated

    const uint64_t requestNowMs = currentUtcMs();
    if (!allowPeer(peer, requestNowMs, 1.0f)) {
        return; // Matchmaking flood suppressed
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
            // Load-aware lobby selection: fill ratio + heartbeat freshness +
            // tick health + preferred-zone affinity. Stable IDs + Lobby-only.
            int bestIdx = -1;
            float bestScore = -1.0e9f;

            for (std::size_t i = 0; i < servers_.size(); ++i) {
                const auto& s = servers_[i];
                if (!s.active) continue;
                if (s.matchState != net::MatchState::Lobby) continue;
                if (s.currentPlayers >= s.maxPlayers) continue;

                // Zone filter
                if (req->preferredZone != MapCropZone::Any && s.zone != req->preferredZone) {
                    continue;
                }

                const float fill = (s.maxPlayers > 0)
                    ? static_cast<float>(s.currentPlayers) / static_cast<float>(s.maxPlayers)
                    : 0.0f;
                const uint64_t ageMs = (requestNowMs > s.lastHeartbeatUtcMs)
                    ? (requestNowMs - s.lastHeartbeatUtcMs) : 0ULL;
                const float freshness = 1.0f - std::clamp(
                    static_cast<float>(ageMs) / static_cast<float>(kServerHeartbeatTimeoutMs), 0.0f, 1.0f);
                const float tickPenalty = std::clamp(s.avgTickMs / 33.4f, 0.0f, 1.0f);
                // Preferred zone is a hard filter above, not a score bonus.
                const float score = fill * 2.0f + freshness * 0.75f - tickPenalty * 0.5f;

                if (score > bestScore) {
                    bestScore = score;
                    bestIdx   = static_cast<int>(i);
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

                std::printf("[MasterServer] Matchmaking routed '%.24s' -> %s:%u (Ticket #%llu, Lobby: %u/%u)\n",
                            req->playerCallsign.data(), resp.serverIp.data(), resp.serverPort,
                            static_cast<unsigned long long>(resp.matchTicket),
                            resp.currentLobbyPlayers, best.maxPlayers);
            } else {
                resp.status = MatchmakeStatus::NoServersAvailable;
                std::printf("[MasterServer] Matchmaking request for '%.24s': No active lobbies available.\n",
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

// ---------------------------------------------------------------------------
// Per-peer rate limiting
// ---------------------------------------------------------------------------

bool MasterServerCore::allowPeer(ENetPeer* peer, uint64_t nowMs, float cost) noexcept {
    if (peer == nullptr) {
        return false;
    }

    PeerRateEntry* target   = nullptr;
    PeerRateEntry* freeSlot = nullptr;
    for (auto& entry : peerRates_) {
        if (entry.peer == peer) {
            target = &entry;
            break;
        }
        if (entry.peer == nullptr && freeSlot == nullptr) {
            freeSlot = &entry;
        }
    }

    if (target == nullptr) {
        target = freeSlot;
        if (target == nullptr) {
            // Table full: evict the least-recently-seen peer entry.
            target = &peerRates_[0];
            for (auto& entry : peerRates_) {
                if (entry.lastSeenMs < target->lastSeenMs) {
                    target = &entry;
                }
            }
        }
        target->peer = peer;
        target->bucket.configure(20.0f, 40.0f); // 20 datagrams/sec, 40 burst
    }

    target->lastSeenMs = nowMs;
    return target->bucket.tryConsume(nowMs, cost);
}

void MasterServerCore::forgetPeer(ENetPeer* peer) noexcept {
    for (auto& entry : peerRates_) {
        if (entry.peer == peer) {
            entry.peer = nullptr;
            entry.bucket.reset();
            entry.lastSeenMs = 0;
            return;
        }
    }
}

bool MasterServerCore::registrationNonceReplayed(uint64_t nonce, uint64_t nowMs) const noexcept {
    if (nonce == 0) {
        return true;
    }
    for (const auto& entry : seenRegistrationNonces_) {
        if (entry.nonce == nonce && entry.seenMs != 0 && nowMs >= entry.seenMs &&
            (nowMs - entry.seenMs) <= kServerRegistrationWindowMs) {
            return true;
        }
    }
    return false;
}

void MasterServerCore::rememberRegistrationNonce(uint64_t nonce, uint64_t nowMs) noexcept {
    if (nonce == 0) {
        return;
    }
    seenRegistrationNonces_[registrationNonceCursor_] = SeenRegistrationNonce{nonce, nowMs};
    registrationNonceCursor_ = (registrationNonceCursor_ + 1) % seenRegistrationNonces_.size();
}

void MasterServerCore::pruneDeadServers(uint64_t nowUtcMs) noexcept {    for (auto& s : servers_) {
        if (s.active) {
            if (nowUtcMs > s.lastHeartbeatUtcMs && (nowUtcMs - s.lastHeartbeatUtcMs) > kServerHeartbeatTimeoutMs) {
                std::printf("[MasterServer] GameServer #%u (%s:%u) timed out (no heartbeat > 10s). Marking offline.\n",
                            s.serverId, s.ip.data(), s.port);
                s.active = false;
                s.peer   = nullptr; // Never retain a dangling/recyclable ENetPeer*
            }
        }
    }
}

} // namespace chernobyl::master
