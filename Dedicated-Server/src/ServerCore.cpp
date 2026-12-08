#include "ServerCore.hpp"

#include <enet/enet.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <random>

namespace chernobyl::server {

using namespace chernobyl::collision; // Allow bare collision:: names (Vec3f, etc.)

namespace {

[[nodiscard]] float distanceSquared3D(const net::Vec3f& a, const net::Vec3f& b) noexcept {
    const float dx = a.x - b.x;
    const float dy = a.y - b.y;
    const float dz = a.z - b.z;
    return dx * dx + dy * dy + dz * dz;
}

[[nodiscard]] float distanceSquared2D(const net::Vec3f& a, const net::Vec2f& b) noexcept {
    const float dx = a.x - b.x;
    const float dy = a.y - b.y;
    return dx * dx + dy * dy;
}

[[nodiscard]] enet_uint32 enetFlagsForChannel(net::NetworkChannel channel) noexcept {
    return (channel == net::NetworkChannel::Movement)
        ? 0U
        : static_cast<enet_uint32>(ENET_PACKET_FLAG_RELIABLE);
}

/// True only for genuine loopback peers (the legacy dev handshake is local-only).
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

// -----------------------------------------------------------------------------
// EmissionZoneManager
// -----------------------------------------------------------------------------

void EmissionZoneManager::reset() noexcept {
    phase            = 0;
    state            = net::EmissionState::Waiting;
    currentCenter    = {0.0f, 0.0f};
    currentRadius    = 200000.0f;
    targetCenter     = {0.0f, 0.0f};
    targetRadius     = 100000.0f;
    phaseTimerSec    = 30.0f;
    phaseDurationSec = 30.0f;
    damagePerSec     = 5.0f;
}

void EmissionZoneManager::step(float dtSec) noexcept {
    phaseTimerSec -= dtSec;

    if (state == net::EmissionState::Shrinking && phaseDurationSec > 0.0f) {
        const float shrinkStep = (currentRadius - targetRadius) * (dtSec / std::max(phaseTimerSec + dtSec, 0.1f));
        currentRadius = std::max(targetRadius, currentRadius - shrinkStep);
    }

    if (phaseTimerSec > 0.0f) {
        return;
    }

    if (state == net::EmissionState::Waiting) {
        state            = net::EmissionState::Shrinking;
        phaseDurationSec = 45.0f;
        phaseTimerSec    = phaseDurationSec;
    } else if (state == net::EmissionState::Shrinking) {
        currentRadius = targetRadius;
        currentCenter = targetCenter;
        ++phase;
        if (targetRadius <= 5000.0f) {
            state            = net::EmissionState::Surge;
            phaseDurationSec = 60.0f;
            phaseTimerSec    = phaseDurationSec;
            damagePerSec     = 20.0f;
        } else {
            state            = net::EmissionState::Waiting;
            targetRadius     = std::max(2500.0f, targetRadius * 0.55f);
            phaseDurationSec = 25.0f;
            phaseTimerSec    = phaseDurationSec;
            damagePerSec    += 3.0f;
        }
    }
}

// -----------------------------------------------------------------------------
// ServerCore
// -----------------------------------------------------------------------------

ServerCore::ServerCore(const ServerConfig& config) noexcept
    : config_(config)
{
    emission_.reset();
    for (uint16_t i = 0; i < net::kMaxLobbyPlayers; ++i) {
        players_[i].playerId = i;
    }
}

ServerCore::~ServerCore() {
    shutdown();
}

uint64_t ServerCore::currentUtcMs() noexcept {
    const auto now = std::chrono::system_clock::now().time_since_epoch();
    return static_cast<uint64_t>(std::chrono::duration_cast<std::chrono::milliseconds>(now).count());
}

bool ServerCore::initialize() {
    if (enet_initialize() != 0) {
        std::fprintf(stderr, "[ServerCore] Failed to initialize ENet.\n");
        return false;
    }
    enetInit_ = true;

    ENetAddress address{};
    address.host = ENET_HOST_ANY;
    address.port = config_.port;

    host_ = enet_host_create(
        &address,
        net::kMaxLobbyPlayers,
        net::kChannelCount,
        0,
        0
    );
    if (host_ == nullptr) {
        std::fprintf(stderr, "[ServerCore] Failed to create ENet server host on UDP port %u.\n", config_.port);
        shutdown();
        return false;
    }

    // Clamp caller-provided QoS tuning into safe compile-time bounds.
    config_.maxSnapshotEntriesPerBatch = static_cast<uint16_t>(
        std::min<uint32_t>(config_.maxSnapshotEntriesPerBatch,
                           static_cast<uint32_t>(net::kSnapshotBatchMaxEntries)));
    config_.pendingAuthCapacity = std::min<uint32_t>(
        config_.pendingAuthCapacity, static_cast<uint32_t>(pendingAuths_.size()));

    handshakeBucket_.configure(static_cast<float>(config_.handshakesPerSec),
                               static_cast<float>(config_.handshakeBurst));
    interestPriority_.fill(0.0f);
    for (auto& pending : pendingAuths_) {
        pending = PendingAuthSlot{};
    }

    lootManager_.initializeMapLoot(currentUtcMs(), 240);
    spatialWorld_.generateTestArena();

    // Initialize server-side authentication key from environment (or CSPRNG/dev fallback; never in /Shared)
    if (const char* envKey = std::getenv("CHERNOBYL_SERVER_KEY")) {
        const std::size_t len = std::min<std::size_t>(std::strlen(envKey), serverAuthKey_.size());
        std::memcpy(serverAuthKey_.data(), envKey, len);
    } else if (config_.allowDevLoopback) {
        // Ephemeral dev-loopback key shared only across local test harness processes.
        // It is public knowledge, so it is only honoured for genuine loopback peers.
        constexpr const char kDevKey[] = "Chernobyl_Local_Dev_Loopback_Key";
        std::memcpy(serverAuthKey_.data(), kDevKey, sizeof(kDevKey) - 1);
        usingDevKey_ = true;
    } else {
        std::random_device rd;
        for (std::size_t i = 0; i < serverAuthKey_.size(); i += 4) {
            const uint32_t r = rd();
            std::memcpy(serverAuthKey_.data() + i, &r, 4);
        }
    }
    // Snap all pre-spawned loot items to actual terrain/floor height
    // (exposed through LootManager's internal array — snapping is done
    //  via the public snap API for each item at init time)
    lootManager_.snapLootToSurfaces([this](collision::Vec3f p) noexcept {
        return spatialWorld_.snapToSurface(p);
    });
    std::printf("[ServerCore] Listening on UDP 0.0.0.0:%u (%uHz, %zu channels, %zu loot items, %u BVH nodes).\n",
                config_.port, config_.tickRateHz, net::kChannelCount,
                lootManager_.activeLootCount(), spatialWorld_.bvhNodeCount());
    if (config_.allowDevLoopback) {
        std::printf("[ServerCore] WARNING: dev-loopback enabled (legacy handshake accepted from 127.0.0.1 only).\n");
    }

    if (config_.enableMasterRegistration) {
        connectToMaster();
    }
    return true;
}

void ServerCore::shutdown() noexcept {
    for (auto& pending : pendingAuths_) {
        pending = PendingAuthSlot{};
    }
    interestPriority_.fill(0.0f);
    if (masterPeer_ != nullptr) {
        enet_peer_disconnect_now(masterPeer_, 0);
        masterPeer_ = nullptr;
    }
    if (host_ != nullptr) {
        for (auto& slot : players_) {
            if (slot.active && slot.peer != nullptr) {
                enet_peer_disconnect_now(slot.peer, 0);
                slot.peer = nullptr;
            }
            slot.active = false;
        }
        enet_host_destroy(host_);
        host_ = nullptr;
    }
    if (enetInit_) {
        enet_deinitialize();
        enetInit_ = false;
    }
}

void ServerCore::tick(float dtSec) noexcept {
    const auto tickStart = std::chrono::steady_clock::now();
    ++tickCounter_;
    pollNetworkEvents();
    expirePendingAuths(currentUtcMs());
    stepMatchLifecycle();
    stepStaminaAndZone(dtSec);

    if (config_.enableMasterRegistration) {
        tickMasterClient(dtSec);
    }

    if (matchState_ == net::MatchState::Active) {
        emission_.step(dtSec);
        emissionBroadcastAccum_ += dtSec;
        if (emissionBroadcastAccum_ >= 1.0f) {
            emissionBroadcastAccum_ = 0.0f;
            broadcastEmissionZone();
        }
    }

    broadcastSnapshotBatches(dtSec);

    // Refresh authoritative ENet RTT telemetry for every connected peer.
    for (auto& player : players_) {
        if (player.active && player.authenticated && player.peer != nullptr) {
            player.rtt.onSample(static_cast<float>(player.peer->roundTripTime));
        }
    }

    // Record zero-allocation 60-tick hitbox snapshot for Lag Compensation (Hit Rewind)
    for (std::size_t i = 0; i < players_.size(); ++i) {
        const PlayerSlot& p = players_[i];
        snapshotScratch_[i] = PlayerHitboxSnapshot{
            .active      = (p.active && p.authenticated && p.alive),
            .position    = p.position,
            .stanceFlags = p.stanceFlags,
        };
    }
    lagCompensator_.recordSnapshot(currentUtcMs(), snapshotScratch_);

    // Periodic per-client connection-quality report.
    netStatsAccumSec_ += dtSec;
    if (netStatsAccumSec_ * 1000.0f >= static_cast<float>(config_.netStatsIntervalMs)) {
        netStatsAccumSec_ = 0.0f;
        avgTickTimeMs_ = (tickTimeSamples_ > 0)
            ? (tickTimeAccumMs_ / static_cast<float>(tickTimeSamples_))
            : (1000.0f / static_cast<float>(config_.tickRateHz));
        tickTimeAccumMs_ = 0.0f;
        tickTimeSamples_ = 0;
        for (auto& player : players_) {
            if (player.active && player.authenticated) {
                sendNetStats(player, currentUtcMs());
            }
        }
        txBytesWindow_ = 0;
    }

    const auto tickEnd = std::chrono::steady_clock::now();
    tickTimeAccumMs_ += std::chrono::duration<float, std::milli>(tickEnd - tickStart).count();
    ++tickTimeSamples_;

    enet_host_flush(host_);
}

void ServerCore::pollNetworkEvents() noexcept {
    ENetEvent event{};
    while (enet_host_service(host_, &event, 0) > 0) {
        if (masterPeer_ != nullptr && event.peer == masterPeer_) {
            if (event.type == ENET_EVENT_TYPE_CONNECT) {
                masterConnected_     = true;
                masterRegistered_    = false;
                masterHeartbeatTimer_ = 0.0f;
                masterRegisterRetryTimer_ = 0.0f;
                std::printf("[ServerCore] Connected to Master Server.\n");
                sendMasterRegistration();
            } else if (event.type == ENET_EVENT_TYPE_RECEIVE) {
                const std::span<const std::byte> datagram(
                    reinterpret_cast<const std::byte*>(event.packet->data),
                    event.packet->dataLength
                );
                handleMasterPacket(datagram);
                enet_packet_destroy(event.packet);
            } else if (event.type == ENET_EVENT_TYPE_DISCONNECT) {
                masterConnected_  = false;
                masterRegistered_ = false;
                masterPeer_       = nullptr; // Never dereference a freed ENetPeer
                std::printf("[ServerCore] Disconnected from Master Server (will retry).\n");
            }
            continue;
        }

        switch (event.type) {
            case ENET_EVENT_TYPE_CONNECT:
                // Give every fresh connection a pre-auth throttle bucket immediately,
                // so opcodes other than Hello are also rate-limited per peer.
                (void)allocatePending(event.peer, currentUtcMs());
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
                handleDisconnect(event.peer);
                break;

            case ENET_EVENT_TYPE_NONE:
            default:
                break;
        }
    }
}

void ServerCore::handleDisconnect(ENetPeer* peer) noexcept {
    // Drop any half-finished challenge so a recycled ENetPeer pointer never
    // inherits a stale nonce/digest or a spent throttle bucket.
    if (PendingAuthSlot* pending = findPendingByPeer(peer)) {
        clearPending(*pending);
    }
    if (PlayerSlot* slot = findPlayerByPeer(peer)) {
        releaseSlot(*slot);
    }
}

void ServerCore::handleDatagram(ENetPeer* peer, std::span<const std::byte> datagram) noexcept {
    const auto headerOpt = net::parseHeader(datagram);
    if (!headerOpt.has_value()) {
        return;
    }
    const net::PacketHeader& header = *headerOpt;

    // ---- Pre-authentication control plane (no player slot required) ----
    if (header.type == net::PacketType::C2S_Hello) {
        handleHello(peer, header, datagram);
        return;
    }
    if (header.type == net::PacketType::C2S_AuthResponse) {
        handleAuthResponse(peer, header, datagram);
        return;
    }
    if (header.type == net::PacketType::C2S_Handshake) {
        handleHandshake(peer, header, datagram);
        return;
    }

    // ---- Authenticated data plane ----
    PlayerSlot* player = findPlayerByPeer(peer);
    if (player == nullptr || !player->authenticated) {
        // Data-plane packets are meaningless before authentication; drop them.
        return;
    }

    // Per-peer datagram budget: drop floods before any parsing work.
    if (!player->packetBucket.tryConsume(currentUtcMs())) {
        ++player->droppedDatagrams;
        return;
    }

    switch (header.type) {
        case net::PacketType::C2S_Heartbeat:
            handleHeartbeat(peer, header, datagram);
            break;
        case net::PacketType::C2S_PlayerInput:
            handlePlayerInput(*player, datagram, header);
            break;
        case net::PacketType::C2S_WeaponFire:
            handleWeaponFire(*player, datagram, header);
            break;
        case net::PacketType::C2S_LootInteract:
            handleLootInteract(*player, datagram, header);
            break;
        case net::PacketType::C2S_NetworkPing:
            handleNetworkPing(*player, datagram, header);
            break;
        case net::PacketType::C2S_ClientAck:
            handleClientAck(*player, datagram, header);
            break;
        default:
            break;
    }
}

PendingAuthSlot* ServerCore::findPendingByPeer(const ENetPeer* peer) noexcept {
    for (auto& pending : pendingAuths_) {
        if (pending.active && pending.peer == peer) {
            return &pending;
        }
    }
    return nullptr;
}

PendingAuthSlot* ServerCore::allocatePending(ENetPeer* peer, uint64_t nowMs) noexcept {
    PendingAuthSlot* existing = findPendingByPeer(peer);
    if (existing != nullptr) {
        return existing;
    }

    std::size_t used = 0;
    for (const auto& pending : pendingAuths_) {
        if (pending.active) {
            ++used;
        }
    }
    if (used >= config_.pendingAuthCapacity) {
        expirePendingAuths(nowMs);

        used = 0;
        for (const auto& pending : pendingAuths_) {
            if (pending.active) {
                ++used;
            }
        }
        if (used >= config_.pendingAuthCapacity) {
            return nullptr;
        }
    }

    for (auto& pending : pendingAuths_) {
        if (!pending.active) {
            pending = PendingAuthSlot{};
            pending.active            = true;
            pending.peer              = peer;
            pending.challengeIssuedMs = nowMs;
            pending.stagingStartedMs  = nowMs;
            pending.bucket.configure(8.0f, 16.0f); // Pre-auth handshake throttle
            return &pending;
        }
    }
    return nullptr;
}

void ServerCore::clearPending(PendingAuthSlot& pending) noexcept {
    pending = PendingAuthSlot{};
}

void ServerCore::expirePendingAuths(uint64_t nowMs) noexcept {
    for (auto& pending : pendingAuths_) {
        if (!pending.active) {
            continue;
        }
        const bool challengeExpired = (nowMs >= pending.challengeIssuedMs)
            && ((nowMs - pending.challengeIssuedMs) > config_.pendingAuthTimeoutMs);
        // Hello retries refresh challengeIssuedMs, so enforce an absolute cap too:
        // a peer cannot hold an ENet slot indefinitely by trickling Hellos.
        const bool lifetimeExpired = (nowMs >= pending.stagingStartedMs)
            && ((nowMs - pending.stagingStartedMs) > config_.pendingAuthLifetimeMs);
        if (challengeExpired || lifetimeExpired) {
            // Reclaim the ENet peer too: ENet's peer slots are a shared, limited
            // resource (100), so idle unauthenticated sockets must not hold them.
            if (pending.peer != nullptr) {
                enet_peer_disconnect_later(pending.peer, 0);
            }
            clearPending(pending);
        }
    }
}

void ServerCore::handleHello(
    ENetPeer* peer,
    const net::PacketHeader& header,
    std::span<const std::byte> datagram) noexcept
{
    // Already-authenticated peers should not re-handshake.
    if (findPlayerByPeer(peer) != nullptr) {
        return;
    }

    // Parse and version-check before spending any shared budget: malformed or
    // stale-build Hellos must never be able to drain the global handshake tokens.
    const auto payloadOpt = net::parsePayload<net::C2S_HelloPacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    const net::C2S_HelloPacket& req = *payloadOpt;

    if (req.protocolVersion != net::kProtocolVersion || req.protocolBuildHash != net::kProtocolBuildHash) {
        net::S2C_HandshakeAckPacket ack{};
        ack.status = net::HandshakeStatus::RejectedVersion;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        enet_peer_disconnect_later(peer, 0);
        return;
    }

    // The dev key is public source knowledge. Never let a remote peer authenticate
    // against it: production nodes must set CHERNOBYL_SERVER_KEY.
    if (usingDevKey_ && !isLoopbackPeer(peer)) {
        net::S2C_HandshakeAckPacket ack{};
        ack.status = net::HandshakeStatus::RejectedAntiCheat;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        enet_peer_disconnect_later(peer, 0);
        return;
    }

    const uint64_t nowMs = currentUtcMs();

    // Stage the challenge without consuming a PlayerSlot (anti slot-exhaustion).
    PendingAuthSlot* pending = allocatePending(peer, nowMs);
    if (pending == nullptr) {
        net::S2C_HandshakeAckPacket ack{};
        ack.status = net::HandshakeStatus::RejectedServerFull;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        enet_peer_disconnect_later(peer, 0);
        return;
    }

    // Per-peer throttle BEFORE the shared budget, so one socket cannot monopolise
    // the global handshake tokens and lock new players out.
    if (!pending->bucket.tryConsume(nowMs)) {
        return; // Repeated Hello from the same peer: drop.
    }
    if (!handshakeBucket_.tryConsume(nowMs)) {
        // Aggregate CPU backstop only: tell the client to retry with backoff and
        // keep the connection open. Never silently strand an otherwise-valid peer.
        net::S2C_HandshakeAckPacket ack{};
        ack.status = net::HandshakeStatus::RejectedRateLimited;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        return;
    }

    // Generate cryptographically random 128-bit challenge nonce per-peer.
    // One process-wide entropy source (constructed once) instead of one per Hello.
    static std::random_device rd;
    for (std::size_t i = 0; i < pending->challengeNonce.size(); i += 4) {
        const uint32_t r = rd();
        std::memcpy(pending->challengeNonce.data() + i, &r, 4);
    }

    pending->challengeIssuedMs     = nowMs;
    pending->clientBuildId         = req.clientBuildId;
    pending->moduleIntegrityDigest = req.moduleIntegrityDigest;
    pending->callsign              = req.playerCallsign;
    pending->failedAttempts        = 0;

    const net::S2C_AuthChallengePacket challenge{
        .challengeNonce    = pending->challengeNonce,
        .serverTimestampMs = nowMs,
    };
    sendPacket(peer, net::PacketType::S2C_AuthChallenge, net::NetworkChannel::Control, challenge);
}

void ServerCore::handleAuthResponse(
    ENetPeer* peer,
    const net::PacketHeader& header,
    std::span<const std::byte> datagram) noexcept
{
    PendingAuthSlot* pending = findPendingByPeer(peer);
    if (pending == nullptr) {
        return; // No challenge was issued to this peer
    }
    if (findPlayerByPeer(peer) != nullptr) {
        clearPending(*pending); // Never re-authenticate an existing/kicked slot
        return;
    }

    const uint64_t nowMs = currentUtcMs();
    if (!pending->bucket.tryConsume(nowMs)) {
        return;
    }

    const auto payloadOpt = net::parsePayload<net::C2S_AuthResponsePacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    const net::C2S_AuthResponsePacket& req = *payloadOpt;

    net::S2C_HandshakeAckPacket ack{
        .status           = net::HandshakeStatus::Accepted,
        .matchState       = matchState_,
        .assignedPlayerId = net::kInvalidPlayerId,
        .serverTickRate   = config_.tickRateHz,
        .serverTimeMs     = nowMs,
        .sessionSalt      = pending->challengeIssuedMs ^ 0xA5A55A5A12345678ULL,
    };

    // Strict RTT window
    if (nowMs < pending->challengeIssuedMs ||
        (nowMs - pending->challengeIssuedMs) > config_.challengeWindowMs) {
        ack.status = net::HandshakeStatus::RejectedTimeout;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        clearPending(*pending);
        enet_peer_disconnect_later(peer, 0);
        return;
    }

    // Constant-time challenge nonce match
    uint8_t nonceDiff = 0;
    for (std::size_t i = 0; i < 16; ++i) {
        nonceDiff |= static_cast<uint8_t>(req.challengeNonce[i] ^ pending->challengeNonce[i]);
    }

    const auto expectedSig = net::computeAuthChallengeResponse(
        pending->challengeNonce,
        pending->challengeIssuedMs,
        pending->moduleIntegrityDigest,
        serverAuthKey_
    );

    if (nonceDiff != 0) {
        // Stale response to a challenge that a newer Hello superseded. This is a
        // normal client retry race, not an attack: ignore it without a strike.
        return;
    }

    if (!crypto::constantTimeEqual(req.responseSignature, expectedSig)) {
        ++pending->failedAttempts;
        ack.status = net::HandshakeStatus::RejectedAntiCheat;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        if (pending->failedAttempts >= 3) {
            clearPending(*pending);
            enet_peer_disconnect_later(peer, 0);
        }
        return;
    }

    // Authentication passed: now (and only now) consume a PlayerSlot.
    PlayerSlot* slot = findPlayerByPeer(peer);
    if (slot == nullptr) {
        slot = allocateSlot(peer);
    }
    if (slot == nullptr) {
        ack.status = net::HandshakeStatus::RejectedServerFull;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        clearPending(*pending);
        enet_peer_disconnect_later(peer, 0);
        return;
    }

    slot->authenticated       = true;
    slot->alive               = true;
    slot->health              = 100;
    slot->radiation           = 0;
    slot->currentStamina      = 100;
    slot->staminaFloat        = 100.0f;
    slot->callsign            = pending->callsign;
    slot->lastTransformTimeMs = nowMs;
    slot->campAnchorPos       = slot->position;
    slot->sessionSalt         = ack.sessionSalt;
    slot->authTimeMs          = nowMs;
    slot->reliableWindow.reset();
    slot->rtt.reset();
    slot->lastAckedSnapshotSeq = 0;
    slot->lastSentSnapshotSeq  = 0;
    slot->droppedDatagrams     = 0;
    slot->snapshotsSent        = 0;
    slot->txBytesWindow        = 0;
    slot->txBytesPerSec        = 0;
    slot->packetBucket.configure(static_cast<float>(config_.packetsPerSecPerClient),
                                 static_cast<float>(config_.packetBurstPerClient));

    ack.assignedPlayerId = slot->playerId;
    sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
    sendInitialLootToPeer(peer);
    sendLoadoutSync(*slot);
    clearPending(*pending);
}

void ServerCore::handleHandshake(
    ENetPeer* peer,
    const net::PacketHeader& header,
    std::span<const std::byte> datagram) noexcept
{
    // Legacy one-shot handshake bypasses the 3-way challenge. It is accepted ONLY
    // from a genuine loopback peer with dev-loopback enabled, never from a remote
    // client, and it can never re-authenticate an existing (or kicked) PlayerSlot.
    if (!config_.allowDevLoopback || !isLoopbackPeer(peer)) {
        net::S2C_HandshakeAckPacket ack{};
        ack.status = net::HandshakeStatus::RejectedAntiCheat;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        enet_peer_disconnect_later(peer, 0);
        return;
    }
    if (findPlayerByPeer(peer) != nullptr) {
        return; // Re-auth/resurrection/kick-bypass guard
    }

    const auto payloadOpt = net::parsePayload<net::C2S_HandshakePacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    const net::C2S_HandshakePacket& req = *payloadOpt;

    const uint64_t nowMs = currentUtcMs();

    // Charge this peer's control bucket first, then the shared CPU backstop.
    PendingAuthSlot* pending = findPendingByPeer(peer);
    if (pending != nullptr && !pending->bucket.tryConsume(nowMs)) {
        return;
    }
    if (!handshakeBucket_.tryConsume(nowMs)) {
        net::S2C_HandshakeAckPacket limited{};
        limited.status = net::HandshakeStatus::RejectedRateLimited;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, limited);
        return;
    }

    const uint64_t timeDeltaMs = (nowMs >= req.timestampUtcMs)
        ? (nowMs - req.timestampUtcMs)
        : (req.timestampUtcMs - nowMs);

    net::S2C_HandshakeAckPacket ack{
        .status           = net::HandshakeStatus::Accepted,
        .matchState       = matchState_,
        .assignedPlayerId = net::kInvalidPlayerId,
        .serverTickRate   = config_.tickRateHz,
        .serverTimeMs     = nowMs,
        .sessionSalt      = req.sessionNonce ^ 0xA5A55A5A12345678ULL,
    };

    if (timeDeltaMs > config_.handshakeWindowMs) {
        ack.status = net::HandshakeStatus::RejectedTimeout;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        enet_peer_disconnect_later(peer, 0);
        return;
    }

    const auto expectedHash = net::computeDynamicSessionHash(
        req.timestampUtcMs,
        req.sessionNonce,
        req.clientBuildId,
        std::array<uint8_t, 32>{},
        serverAuthKey_
    );
    if (!crypto::constantTimeEqual(req.dynamicSessionHash, expectedHash)) {
        ack.status = net::HandshakeStatus::RejectedAntiCheat;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        enet_peer_disconnect_later(peer, 0);
        return;
    }

    PlayerSlot* slot = findPlayerByPeer(peer);
    if (slot == nullptr) {
        slot = allocateSlot(peer);
    }
    if (slot == nullptr) {
        ack.status = net::HandshakeStatus::RejectedServerFull;
        sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
        enet_peer_disconnect_later(peer, 0);
        return;
    }

    slot->authenticated       = true;
    slot->alive               = true;
    slot->health              = 100;
    slot->radiation           = 0;
    slot->currentStamina      = 100;
    slot->staminaFloat        = 100.0f;
    slot->callsign            = req.playerCallsign;
    slot->lastTransformTimeMs = nowMs;
    slot->campAnchorPos       = slot->position;
    slot->sessionSalt         = ack.sessionSalt;
    slot->authTimeMs          = nowMs;
    slot->reliableWindow.reset();
    slot->rtt.reset();
    slot->packetBucket.configure(static_cast<float>(config_.packetsPerSecPerClient),
                                 static_cast<float>(config_.packetBurstPerClient));

    ack.assignedPlayerId = slot->playerId;
    sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
    sendInitialLootToPeer(peer);
    sendLoadoutSync(*slot);
    if (pending != nullptr) {
        clearPending(*pending);
    }
}

void ServerCore::handleHeartbeat(
    ENetPeer* peer,
    const net::PacketHeader& header,
    std::span<const std::byte> datagram) noexcept
{
    const auto payloadOpt = net::parsePayload<net::HeartbeatPacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    PlayerSlot* heartbeatPlayer = findPlayerByPeer(peer);
    const uint64_t sessionSalt = (heartbeatPlayer != nullptr) ? heartbeatPlayer->sessionSalt : 0ULL;
    const net::HeartbeatPacket reply{
        .clientTimeMs   = payloadOpt->clientTimeMs,
        .challengeNonce = payloadOpt->challengeNonce,
        .responseDigest = net::computeHeartbeatResponse(
            sessionSalt,
            payloadOpt->challengeNonce,
            payloadOpt->clientTimeMs,
            serverAuthKey_),
    };
    sendPacket(peer, net::PacketType::S2C_HeartbeatAck, net::NetworkChannel::Control, reply);
}

void ServerCore::handlePlayerInput(
    PlayerSlot& player,
    std::span<const std::byte> datagram,
    const net::PacketHeader& header) noexcept
{
    if (!player.alive) {
        return;
    }
    const auto payloadOpt = net::parsePayload<net::C2S_PlayerInputPacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    const net::C2S_PlayerInputPacket& input = *payloadOpt;

    if (!net::isFiniteVec3f(input.position)) {
        return;
    }

    if (input.inputSequence <= player.lastInputSeq && player.lastInputSeq != 0) {
        return;
    }

    const uint64_t nowMs = currentUtcMs();
    net::Vec3f acceptedPosition = input.position;
    if (player.lastTransformTimeMs > 0 && player.lastInputSeq > 0) {
        const float dtSec = std::max(0.016f, static_cast<float>(nowMs - player.lastTransformTimeMs) / 1000.0f);
        const float maxDelta = config_.maxSpeedCmPerSec * dtSec + 300.0f;
        const float distSq = distanceSquared3D(player.position, input.position);
        if (distSq > maxDelta * maxDelta) {
            // Rate-limit violation counting: a single client-side discontinuity
            // (respawn/root-motion snap) produces a burst of inputs and must not
            // instantly add up to a kick.
            if (player.lastViolationMs != 0 && (nowMs - player.lastViolationMs) > 2000ULL) {
                player.speedViolations = 0;
            }
            if (player.lastViolationMs == 0 || (nowMs - player.lastViolationMs) > 250ULL) {
                ++player.speedViolations;
                player.lastViolationMs = nowMs;
            }
            if (config_.maxSpeedViolationsBeforeKick > 0 &&
                player.speedViolations >= config_.maxSpeedViolationsBeforeKick) {
                kickPlayer(player, net::DisconnectReason::AntiCheatKick);
                return;
            }

            // Accept a position clamped to the maximum legal step so an honest
            // player recovers from a snap, while a teleporter only ever moves at
            // the same max speed as everyone else.
            const float dist = std::sqrt(distSq);
            const float scale = (dist > 0.0f) ? (maxDelta / dist) : 0.0f;
            acceptedPosition.x = player.position.x + (input.position.x - player.position.x) * scale;
            acceptedPosition.y = player.position.y + (input.position.y - player.position.y) * scale;
            acceptedPosition.z = player.position.z + (input.position.z - player.position.z) * scale;
        }
    }

    // Authoritative stamina validation for Tactical Slide & Slide-Cancel (prevents infinite slide-cancel exploits)
    uint16_t validatedFlags = input.stanceFlags;
    const bool enteringSlide =
        ((validatedFlags & net::FLAG_SLIDING) != 0) && ((player.stanceFlags & net::FLAG_SLIDING) == 0);
    const bool enteringSlideCancel =
        ((validatedFlags & net::FLAG_SLIDE_CANCEL) != 0) && ((player.stanceFlags & net::FLAG_SLIDE_CANCEL) == 0);

    if (enteringSlide) {
        if (player.currentStamina >= net::kSlideStaminaCost) {
            player.staminaFloat -= static_cast<float>(net::kSlideStaminaCost);
            player.currentStamina = static_cast<uint8_t>(player.staminaFloat);
        } else {
            validatedFlags &= static_cast<uint16_t>(~net::FLAG_SLIDING);
        }
    }

    if (enteringSlideCancel) {
        if (player.currentStamina >= net::kSlideCancelStaminaCost) {
            player.staminaFloat -= static_cast<float>(net::kSlideCancelStaminaCost);
            player.currentStamina = static_cast<uint8_t>(player.staminaFloat);
        } else {
            validatedFlags &= static_cast<uint16_t>(~net::FLAG_SLIDE_CANCEL);
        }
    }

    player.lastInputSeq        = input.inputSequence;
    player.lastClientTick      = input.clientTick;
    player.position            = acceptedPosition;
    player.velocity            = input.velocity;
    player.yawQuantized        = input.yawQuantized;
    player.pitchQuantized      = input.pitchQuantized;
    player.stanceFlags         = validatedFlags;
    player.slidePhase          = input.slidePhase;
    player.equippedWeaponId    = input.equippedWeaponId;
    player.lastTransformTimeMs = nowMs;
}

void ServerCore::handleWeaponFire(
    PlayerSlot& player,
    std::span<const std::byte> datagram,
    const net::PacketHeader& header) noexcept
{
    if (!player.alive) {
        return;
    }
    const auto payloadOpt = net::parsePayload<net::C2S_WeaponFirePacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    const net::C2S_WeaponFirePacket& shot = *payloadOpt;
    if (!net::isFiniteVec3f(shot.muzzleOrigin) || !net::isFiniteVec3f(shot.aimDirection)) {
        return;
    }

    // Replay protection: each shot sequence is applied at most once.
    if (!player.reliableWindow.accept(shot.shotSequence)) {
        return;
    }
    const uint64_t nowMs = currentUtcMs();

    // Weapon penetration power by weapon ID range (TODO: extend via loadout table)
    auto getWeaponPen = [](uint16_t wid) noexcept -> uint8_t {
        if (wid >= 100 && wid < 150) return 12; // 5.45x39 / intermediate calibers
        if (wid >= 150 && wid < 200) return 20; // 9x39 subsonic (AS Val)
        if (wid >= 200 && wid < 300) return  5; // pistol calibers
        return 10;
    };
    const uint8_t weaponPen = getWeaponPen(shot.weaponId);

    for (auto& target : players_) {
        if (!target.active || !target.authenticated || !target.alive || target.playerId == player.playerId) {
            continue;
        }

        // Rewind target hitbox to clientRenderTimestampMs (clamped to max 250ms rewind)
        net::Vec3f targetBasePos = target.position;
        float capsuleHeightCm    = LagCompensator::capsuleHeightForStance(target.stanceFlags);
        (void)lagCompensator_.getRewoundPlayerPose(
            target.playerId,
            nowMs,
            shot.clientRenderTimestampMs,
            targetBasePos,
            capsuleHeightCm
        );

        float hitDistCm = 0.0f;
        if (LagCompensator::rayIntersectsCapsule(
                shot.muzzleOrigin,
                shot.aimDirection,
                targetBasePos,
                capsuleHeightCm,
                kPlayerCapsuleRadiusCm,
                hitDistCm))
        {
            // Wall-occlusion check via BVH raycaster before confirming the hit
            const collision::Vec3f muzzle{shot.muzzleOrigin.x, shot.muzzleOrigin.y, shot.muzzleOrigin.z};
            const collision::Vec3f targetPt{
                targetBasePos.x,
                targetBasePos.y,
                targetBasePos.z + capsuleHeightCm * 0.5f
            };
            if (!spatialWorld_.validateShotLineOfSight(muzzle, targetPt, weaponPen)) {
                continue; // Blocked by wall
            }

            constexpr uint16_t kBaseDamage = 35;
            const uint16_t applied = std::min<uint16_t>(kBaseDamage, target.health);
            target.health = static_cast<uint8_t>(target.health - applied);
            target.lastDamageTick = tickCounter_;
            const bool killed = (target.health == 0);
            if (killed) {
                target.alive = false;
                target.stanceFlags |= net::FLAG_DEAD;
                if (alivePlayers_ > 0) {
                    --alivePlayers_;
                }
            }

            const net::S2C_HitConfirmPacket hit{
                .attackerId        = player.playerId,
                .victimId          = target.playerId,
                .damageDealt       = applied,
                .victimHealthAfter = target.health,
                .hitZone           = net::HitZone::Thorax,
                .isKill            = static_cast<uint8_t>(killed ? 1 : 0),
                .reserved          = 0,
            };
            broadcastPacket(net::PacketType::S2C_HitConfirm, net::NetworkChannel::Gameplay, hit);
            break;
        }
    }
}

void ServerCore::handleLootInteract(
    PlayerSlot& player,
    std::span<const std::byte> datagram,
    const net::PacketHeader& header) noexcept
{
    const auto payloadOpt = net::parsePayload<net::C2S_LootInteractPacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }

    if (!lootManager_.validateAndPickup(
            payloadOpt->lootInstanceId,
            player.position,
            player.alive,
            player.loadout))
    {
        return;
    }

    if (player.equippedWeaponId == 0 && player.loadout.primaryWeaponId != 0) {
        player.equippedWeaponId = player.loadout.primaryWeaponId;
    }

    const net::S2C_LootStateUpdatePacket update{
        .lootInstanceId = payloadOpt->lootInstanceId,
        .looterPlayerId = player.playerId,
        .isLooted       = 1,
        .reserved       = 0,
    };
    broadcastPacket(net::PacketType::S2C_LootStateUpdate, net::NetworkChannel::Gameplay, update);
    sendLoadoutSync(player);
}

void ServerCore::sendInitialLootToPeer(ENetPeer* peer) noexcept {
    net::S2C_LootSpawnBatchPacket batch{};
    std::size_t idx = 0;
    uint16_t batchIndex = 0;
    while (lootManager_.buildSpawnBatch(idx, batchIndex, batch)) {
        sendPacket(peer, net::PacketType::S2C_LootSpawnBatch, net::NetworkChannel::Gameplay, batch);
        idx += batch.itemCount;
        ++batchIndex;
    }
}

void ServerCore::sendLoadoutSync(const PlayerSlot& player) noexcept {
    const net::S2C_LoadoutSyncPacket msg{
        .targetPlayerId = player.playerId,
        .health         = player.health,
        .radiation      = player.radiation,
        .loadout        = player.loadout,
    };
    sendPacket(player.peer, net::PacketType::S2C_LoadoutSync, net::NetworkChannel::Gameplay, msg);
}

void ServerCore::stepMatchLifecycle() noexcept {
    if (matchState_ == net::MatchState::Lobby && activePlayers_ >= config_.minPlayersToStart) {
        matchState_ = net::MatchState::Active;
        emission_.reset();
        broadcastMatchState();
    } else if (matchState_ == net::MatchState::Active && activePlayers_ >= 2 && alivePlayers_ <= 1) {
        matchState_ = net::MatchState::Ended;
        broadcastMatchState();
    } else if (matchState_ == net::MatchState::Ended && activePlayers_ == 0) {
        matchState_ = net::MatchState::Lobby;
        emission_.reset();
    }
}

void ServerCore::stepStaminaAndZone(float dtSec) noexcept {
    const float campRadiusSq = config_.antiCampRadiusCm * config_.antiCampRadiusCm;
    const float zoneRadiusSq = emission_.currentRadius * emission_.currentRadius;

    for (auto& player : players_) {
        if (!player.active || !player.authenticated || !player.alive) {
            continue;
        }

        // Authoritative stamina drain/regeneration
        if ((player.stanceFlags & net::FLAG_SPRINTING) != 0) {
            player.staminaFloat = std::max(0.0f, player.staminaFloat - 8.0f * dtSec);
        } else if ((player.stanceFlags & net::FLAG_SLIDING) == 0) {
            player.staminaFloat = std::min(100.0f, player.staminaFloat + 14.0f * dtSec);
        }
        player.currentStamina = static_cast<uint8_t>(player.staminaFloat);

        if (matchState_ != net::MatchState::Active) {
            continue;
        }

        // Emission Safe-Zone radiation damage
        if (distanceSquared2D(player.position, emission_.currentCenter) > zoneRadiusSq) {
            applyRadiationDamage(player, emission_.damagePerSec * dtSec);
        }

        // Anti-Camping 5m stationary tracker
        if (distanceSquared3D(player.position, player.campAnchorPos) <= campRadiusSq) {
            player.stationarySeconds += dtSec;
            if (player.stationarySeconds >= config_.antiCampThresholdSec) {
                if (!player.campingFlagged) {
                    player.campingFlagged = true;
                    const net::S2C_AntiCampEventPacket alert{
                        .type           = net::AntiCampType::RadiationPocketSpawn,
                        .severity       = 1,
                        .targetPlayerId = player.playerId,
                        .worldLocation  = player.position,
                        .radiusMeters   = 5.0f,
                        .durationSec    = 15.0f,
                    };
                    broadcastPacket(net::PacketType::S2C_AntiCampEvent, net::NetworkChannel::Gameplay, alert);
                }
                applyRadiationDamage(player, config_.antiCampDamagePerSec * dtSec);
            }
        } else {
            player.campAnchorPos     = player.position;
            player.stationarySeconds = 0.0f;
            player.campingFlagged    = false;
        }
    }
}

void ServerCore::applyRadiationDamage(PlayerSlot& player, float damage) noexcept {
    if (!player.alive) {
        return;
    }
    player.radiationDamageAccum += damage;
    if (player.radiationDamageAccum >= 1.0f) {
        const uint8_t wholeDamage = static_cast<uint8_t>(player.radiationDamageAccum);
        player.radiationDamageAccum -= static_cast<float>(wholeDamage);
        player.radiation = static_cast<uint8_t>(std::min<uint16_t>(100, player.radiation + wholeDamage));
        player.health    = (player.health > wholeDamage) ? static_cast<uint8_t>(player.health - wholeDamage) : 0;
        player.lastDamageTick = tickCounter_;
        if (player.health == 0) {
            player.alive = false;
            player.stanceFlags |= net::FLAG_DEAD;
            if (alivePlayers_ > 0) {
                --alivePlayers_;
            }
        }
    }
}

void ServerCore::handleNetworkPing(
    PlayerSlot& player,
    std::span<const std::byte> datagram,
    const net::PacketHeader& header) noexcept
{
    const auto payloadOpt = net::parsePayload<net::C2S_NetworkPingPacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    const net::S2C_NetworkPongPacket pong{
        .clientSendMs      = payloadOpt->clientSendMs,
        .serverRecvMs      = currentUtcMs(),
        .serverTick        = tickCounter_,
        .lastAckedSnapshot = player.lastAckedSnapshotSeq,
    };
    // Pong is telemetry: never retransmit stale latency samples.
    sendPacketRaw(player.peer, net::PacketType::S2C_NetworkPong, net::NetworkChannel::Control, pong, false);
}

void ServerCore::handleClientAck(
    PlayerSlot& player,
    std::span<const std::byte> datagram,
    const net::PacketHeader& header) noexcept
{
    const auto payloadOpt = net::parsePayload<net::C2S_ClientAckPacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    if (payloadOpt->ackedSnapshotSeq > player.lastAckedSnapshotSeq) {
        player.lastAckedSnapshotSeq = payloadOpt->ackedSnapshotSeq;
    }
    player.clientReportedRttMs        = payloadOpt->rttMs;
    player.clientReportedLossPermille = std::min<uint16_t>(payloadOpt->lossPermille, 1000);
}

void ServerCore::kickPlayer(PlayerSlot& player, net::DisconnectReason reason) noexcept {
    if (player.peer != nullptr) {
        const net::S2C_DisconnectPacket msg{
            .reason    = reason,
            .reserved0 = 0,
            .reserved1 = 0,
        };
        sendPacket(player.peer, net::PacketType::S2C_Disconnect, net::NetworkChannel::Control, msg);
        enet_peer_disconnect_later(player.peer, 0);
    }
    // Stop processing further datagrams; ENet's DISCONNECT event reclaims the slot.
    player.authenticated = false;
}

void ServerCore::broadcastSnapshotBatches(float dtSec) noexcept {
    if (activePlayers_ == 0) {
        return;
    }

    // Per-observer MTU/budget guard: bound how many entries may ship per tick.
    constexpr std::size_t kBatchOverheadBytes =
        sizeof(net::PacketHeader) + sizeof(net::S2C_PlayerStateBatchHeader);
    std::size_t maxEntriesByBudget = 0;
    if (static_cast<std::size_t>(config_.maxSnapshotBytesPerTick) > kBatchOverheadBytes) {
        maxEntriesByBudget = (static_cast<std::size_t>(config_.maxSnapshotBytesPerTick) - kBatchOverheadBytes)
                           / sizeof(net::S2C_PlayerStatePacket);
    }
    const std::size_t maxEntries = std::min<std::size_t>({
        static_cast<std::size_t>(config_.maxSnapshotEntriesPerBatch),
        net::kSnapshotBatchMaxEntries,
        maxEntriesByBudget,
    });
    if (maxEntries == 0) {
        return;
    }

    // Reserve at least half of every batch for ordinary relevance selection so a
    // damage storm (e.g. an emission damaging many players) can never starve the
    // nearby undamaged players an observer actually needs to see.
    const std::size_t maxForcedPerBatch =
        std::max<std::size_t>(1, maxEntries / 2);
    const float forcedRangeSq = net::kInterestMidRadiusCm * net::kInterestMidRadiusCm;

    for (auto& observer : players_) {
        if (!observer.active || !observer.authenticated || observer.peer == nullptr) {
            continue;
        }

        batchSelection_.clear();
        std::size_t forcedCount = 0;

        for (const auto& target : players_) {
            if (!target.active || !target.authenticated) {
                continue;
            }

            const float distSq = distanceSquared3D(observer.position, target.position);
            const float gain   = net::interestGainPerSecSq(distSq);
            float& priority = interestPriority_[
                static_cast<std::size_t>(observer.playerId) * net::kMaxLobbyPlayers + target.playerId];

            if (gain <= 0.0f) {
                priority = 0.0f; // Outside cull radius
                continue;
            }

            priority = std::min(priority + gain * dtSec, net::kPriorityMaxAccum);

            const bool self = (target.playerId == observer.playerId);
            const bool recentlyDamaged =
                target.lastDamageTick != 0 && (tickCounter_ - target.lastDamageTick) <= 2U;
            const bool forced = self ||
                (recentlyDamaged && distSq <= forcedRangeSq && forcedCount < maxForcedPerBatch);

            if (forced) {
                if (!self) {
                    ++forcedCount;
                }
                // Self always wins; nearby damage gets a small boost, not absolute priority.
                batchSelection_.insert(target.playerId, priority + (self ? 1000.0f : 2.0f));
            } else if (priority >= net::kPriorityThreshold) {
                batchSelection_.insert(target.playerId, priority);
            }
        }

        const std::size_t count = std::min(batchSelection_.size(), maxEntries);
        if (count == 0) {
            continue;
        }

        const std::size_t observerRow =
            static_cast<std::size_t>(observer.playerId) * net::kMaxLobbyPlayers;
        for (std::size_t i = 0; i < count; ++i) {
            const uint16_t targetId = batchSelection_.playerIdAt(i);

            // Reset shipped entries to zero. Near-tier gain (2/tick at 60Hz) refills
            // above threshold in a single tick, so a lone target still ships every
            // tick; under contention (>maxEntries near targets) unshipped saturated
            // entries strictly outrank just-shipped ones and rotate in next tick.
            float& targetPriority = interestPriority_[observerRow + targetId];
            targetPriority = 0.0f;

            const PlayerSlot& target = players_[targetId];
            batchEntries_[i] = net::S2C_PlayerStatePacket{
                .playerId         = target.playerId,
                .stanceFlags      = target.stanceFlags,
                .lastAckedInput   = target.lastInputSeq,
                .position         = target.position,
                .velocity         = target.velocity,
                .yawQuantized     = target.yawQuantized,
                .pitchQuantized   = target.pitchQuantized,
                .currentStamina   = target.currentStamina,
                .health           = target.health,
                .radiation        = target.radiation,
                .slidePhase       = target.slidePhase,
                .equippedWeaponId = target.equippedWeaponId,
            };
        }

        const uint32_t snapshotSeq = ++snapshotSeq_;
        sendStateBatchTo(
            observer,
            std::span<const net::S2C_PlayerStatePacket>(batchEntries_.data(), count),
            snapshotSeq);
    }
}

void ServerCore::sendStateBatchTo(
    PlayerSlot& observer,
    std::span<const net::S2C_PlayerStatePacket> entries,
    uint32_t snapshotSeq) noexcept
{
    if (observer.peer == nullptr || entries.empty()) {
        return;
    }

    const std::size_t bytes = net::serializePlayerStateBatch(
        txBuffer_, ++txSequence_, currentUtcMs(), snapshotSeq, observer.playerId, entries);
    if (bytes == 0) {
        return;
    }

    ENetPacket* packet = enet_packet_create(txBuffer_.data(), bytes, 0); // Unreliable sequenced
    if (packet == nullptr) {
        return;
    }
    if (enet_peer_send(observer.peer, static_cast<enet_uint8>(net::NetworkChannel::Movement), packet) != 0) {
        enet_packet_destroy(packet);
        return;
    }

    observer.lastSentSnapshotSeq = snapshotSeq;
    ++observer.snapshotsSent;
    observer.txBytesWindow += static_cast<uint32_t>(bytes);
    txBytesWindow_         += static_cast<uint32_t>(bytes);
}

void ServerCore::sendNetStats(PlayerSlot& player, uint64_t nowMs) noexcept {
    (void)nowMs;
    if (player.peer == nullptr) {
        return;
    }

    uint16_t lossPermille = 0;
    if (player.peer->packetsSent > 0) {
        const uint64_t scaled =
            static_cast<uint64_t>(player.peer->packetLoss) * 1000ULL
            / static_cast<uint64_t>(ENET_PEER_PACKET_LOSS_SCALE);
        lossPermille = static_cast<uint16_t>(std::min<uint64_t>(scaled, 1000ULL));
    }

    const float intervalSec =
        static_cast<float>(std::max<uint32_t>(config_.netStatsIntervalMs, 1U)) / 1000.0f;
    const uint32_t globalBytesPerSec =
        static_cast<uint32_t>(static_cast<float>(txBytesWindow_) / intervalSec);

    const net::S2C_NetStatsPacket stats{
        .tickRate            = static_cast<uint16_t>(config_.tickRateHz),
        .activePlayers       = activePlayers_,
        .alivePlayers        = alivePlayers_,
        .yourRttMs           = player.rtt.srttRounded(),
        .yourJitterMs        = player.rtt.jitterRounded(),
        .yourLossPermille    = lossPermille,
        .serverTick          = tickCounter_,
        .avgTickTimeMs       = avgTickTimeMs_,
        .serverTxBytesPerSec = globalBytesPerSec,
    };
    sendPacketRaw(player.peer, net::PacketType::S2C_NetStats, net::NetworkChannel::Control, stats, false);

    player.txBytesPerSec = static_cast<uint32_t>(static_cast<float>(player.txBytesWindow) / intervalSec);
    player.txBytesWindow = 0;
}

void ServerCore::broadcastEmissionZone() noexcept {
    const net::S2C_EmissionZonePacket zone{
        .phase            = emission_.phase,
        .state            = emission_.state,
        .alivePlayers     = alivePlayers_,
        .currentCenter    = emission_.currentCenter,
        .currentRadius    = emission_.currentRadius,
        .targetCenter     = emission_.targetCenter,
        .targetRadius     = emission_.targetRadius,
        .timeRemainingSec = emission_.phaseTimerSec,
    };
    broadcastPacket(net::PacketType::S2C_EmissionZone, net::NetworkChannel::Gameplay, zone);
}

void ServerCore::broadcastMatchState() noexcept {
    const net::S2C_MatchStatePacket msg{
        .state        = matchState_,
        .reserved     = 0,
        .alivePlayers = alivePlayers_,
        .serverTimeMs = currentUtcMs(),
    };
    broadcastPacket(net::PacketType::S2C_MatchState, net::NetworkChannel::Control, msg);
}

template <net::WirePacket PayloadT>
void ServerCore::sendPacket(
    ENetPeer* peer,
    net::PacketType type,
    net::NetworkChannel channel,
    const PayloadT& payload) noexcept
{
    if (peer == nullptr) {
        return;
    }
    const std::size_t bytes = net::serializePacket(
        txBuffer_, type, channel, ++txSequence_, currentUtcMs(), payload
    );
    if (bytes == 0) {
        return;
    }

    ENetPacket* packet = enet_packet_create(txBuffer_.data(), bytes, enetFlagsForChannel(channel));
    if (packet != nullptr) {
        if (enet_peer_send(peer, static_cast<enet_uint8>(channel), packet) != 0) {
            enet_packet_destroy(packet);
        }
    }
}

template <net::WirePacket PayloadT>
void ServerCore::sendPacketRaw(
    ENetPeer* peer,
    net::PacketType type,
    net::NetworkChannel channel,
    const PayloadT& payload,
    bool reliable) noexcept
{
    if (peer == nullptr) {
        return;
    }
    const std::size_t bytes = net::serializePacket(
        txBuffer_, type, channel, ++txSequence_, currentUtcMs(), payload
    );
    if (bytes == 0) {
        return;
    }

    const enet_uint32 flags = static_cast<enet_uint32>(reliable ? ENET_PACKET_FLAG_RELIABLE : 0);
    ENetPacket* packet = enet_packet_create(txBuffer_.data(), bytes, flags);
    if (packet == nullptr) {
        return;
    }
    if (enet_peer_send(peer, static_cast<enet_uint8>(channel), packet) != 0) {
        enet_packet_destroy(packet);
    }
}

template <net::WirePacket PayloadT>
void ServerCore::broadcastPacket(
    net::PacketType type,
    net::NetworkChannel channel,
    const PayloadT& payload) noexcept
{
    if (host_ == nullptr) {
        return;
    }
    const std::size_t bytes = net::serializePacket(
        txBuffer_, type, channel, ++txSequence_, currentUtcMs(), payload
    );
    if (bytes == 0) {
        return;
    }

    ENetPacket* packet = enet_packet_create(txBuffer_.data(), bytes, enetFlagsForChannel(channel));
    if (packet != nullptr) {
        enet_host_broadcast(host_, static_cast<enet_uint8>(channel), packet);
    }
}

PlayerSlot* ServerCore::findPlayerByPeer(const ENetPeer* peer) noexcept {
    for (auto& slot : players_) {
        if (slot.active && slot.peer == peer) {
            return &slot;
        }
    }
    return nullptr;
}

PlayerSlot* ServerCore::allocateSlot(ENetPeer* peer) noexcept {
    for (auto& slot : players_) {
        if (!slot.active) {
            const uint16_t id = slot.playerId;
            slot = PlayerSlot{};
            slot.playerId = id;
            slot.peer     = peer;
            slot.active   = true;
            ++activePlayers_;
            ++alivePlayers_;
            return &slot;
        }
    }
    return nullptr;
}

void ServerCore::releaseSlot(PlayerSlot& slot) noexcept {
    if (slot.active) {
        if (slot.alive && alivePlayers_ > 0) {
            --alivePlayers_;
        }
        if (activePlayers_ > 0) {
            --activePlayers_;
        }
    }

    // Drop all interest priorities involving this slot so a recycled PlayerSlot
    // never inherits another player's replication budget.
    if (slot.playerId < net::kMaxLobbyPlayers) {
        const std::size_t rowOffset = static_cast<std::size_t>(slot.playerId) * net::kMaxLobbyPlayers;
        for (std::size_t i = 0; i < net::kMaxLobbyPlayers; ++i) {
            interestPriority_[rowOffset + i] = 0.0f;
            interestPriority_[i * net::kMaxLobbyPlayers + slot.playerId] = 0.0f;
        }
    }

    const uint16_t id = slot.playerId;
    slot = PlayerSlot{};
    slot.playerId = id;
}

// ---------------------------------------------------------------------------
// Master Server Coordination
// ---------------------------------------------------------------------------

void ServerCore::connectToMaster() noexcept {
    if (host_ == nullptr) return;

    char ip[64]{"127.0.0.1"};
    uint16_t port = master::kDefaultMasterPort;

    const char* colon = std::strchr(config_.masterHost.data(), ':');
    if (colon != nullptr) {
        const std::size_t ipLen = static_cast<std::size_t>(colon - config_.masterHost.data());
        if (ipLen < sizeof(ip)) {
            std::memcpy(ip, config_.masterHost.data(), ipLen);
            ip[ipLen] = '\0';
        }
        port = static_cast<uint16_t>(std::atoi(colon + 1));
    } else if (config_.masterHost[0] != '\0') {
        std::snprintf(ip, sizeof(ip), "%s", config_.masterHost.data());
    }

    ENetAddress masterAddr{};
    enet_address_set_host(&masterAddr, ip);
    masterAddr.port = port;

    masterPeer_ = enet_host_connect(host_, &masterAddr, 2, 0);
    if (masterPeer_ == nullptr) {
        std::fprintf(stderr, "[ServerCore] Failed to initiate connection to Master Server at %s:%u\n", ip, port);
    } else {
        std::printf("[ServerCore] Initiated connection to Master Server at %s:%u...\n", ip, port);
    }
}

void ServerCore::sendMasterRegistration() noexcept {
    if (masterPeer_ == nullptr || !masterConnected_) return;

    master::ServerRegisterReqPacket req{};
    req.gamePort       = config_.port;
    req.zone           = master::MapCropZone::Pripyat;
    req.maxPlayers     = net::kMaxLobbyPlayers;
    req.currentPlayers = activePlayers_;
    req.matchState     = matchState_;
    req.avgTickMs      = avgTickTimeMs_;
    std::snprintf(req.serverName.data(), req.serverName.size(), "Chernobyl_%u", config_.port);
    req.timestampUtcMs = currentUtcMs();
    static std::random_device registrationRng;
    req.registrationNonce =
        (static_cast<uint64_t>(registrationRng()) << 32) ^ static_cast<uint64_t>(registrationRng());
    req.authDigest     = master::computeServerRegistrationProof(
        req.serverName, req.gamePort, req.zone,
        req.maxPlayers, req.currentPlayers, req.matchState, req.avgTickMs,
        req.registrationNonce, req.timestampUtcMs, serverAuthKey_);

    const std::size_t bytes = master::serializeMasterPacket(
        txBuffer_, master::MasterPacketType::ServerRegisterRequest, ++txSequence_, currentUtcMs(), req
    );
    if (bytes > 0) {
        ENetPacket* pkt = enet_packet_create(txBuffer_.data(), bytes, static_cast<enet_uint32>(ENET_PACKET_FLAG_RELIABLE));
        if (pkt != nullptr) {
            enet_peer_send(masterPeer_, 0, pkt);
        }
    }
}

void ServerCore::sendMasterHeartbeat() noexcept {
    if (masterPeer_ == nullptr || !masterConnected_ || !masterRegistered_) return;

    master::ServerHeartbeatReqPacket req{};
    req.serverId       = assignedMasterServerId_;
    req.currentPlayers = activePlayers_;
    req.matchState     = matchState_;
    req.avgTickMs      = avgTickTimeMs_;
    req.timestampUtcMs = currentUtcMs();

    const std::size_t bytes = master::serializeMasterPacket(
        txBuffer_, master::MasterPacketType::ServerHeartbeatRequest, ++txSequence_, currentUtcMs(), req
    );
    if (bytes > 0) {
        ENetPacket* pkt = enet_packet_create(txBuffer_.data(), bytes, 0);
        if (pkt != nullptr) {
            enet_peer_send(masterPeer_, 0, pkt);
        }
    }
}

void ServerCore::handleMasterPacket(std::span<const std::byte> datagram) noexcept {
    const auto hdr = master::parseMasterHeader(datagram);
    if (!hdr.has_value()) return;

    if (hdr->type == master::MasterPacketType::ServerRegisterResponse) {
        const auto resp = master::parseMasterPayload<master::ServerRegisterRespPacket>(datagram, *hdr);
        if (resp.has_value() && resp->success == 1) {
            assignedMasterServerId_ = resp->assignedServerId;
            masterRegistered_ = true;
            std::printf("[ServerCore] Successfully registered with Master Server as #%u (Heartbeat: %us)\n",
                        assignedMasterServerId_, resp->heartbeatIntervalSec);
        } else if (resp.has_value()) {
            std::fprintf(stderr,
                         "[ServerCore] Master rejected registration (retrying in 3s).\n");
        }
    } else if (hdr->type == master::MasterPacketType::ServerHeartbeatResponse) {
        const auto resp = master::parseMasterPayload<master::ServerHeartbeatRespPacket>(datagram, *hdr);
        if (resp.has_value() && resp->acknowledged == 0) {
            // The master pruned us (e.g. a long stall) or never had us listed.
            masterRegistered_ = false;
            masterRegisterRetryTimer_ = 0.0f;
            std::fprintf(stderr, "[ServerCore] Master no longer recognises this node; re-registering.\n");
        }
    }
}

void ServerCore::tickMasterClient(float dtSec) noexcept {
    if (!masterConnected_) {
        // Reconnect loop when the master link drops (or the initial connect fails).
        if (masterPeer_ == nullptr) {
            masterReconnectTimer_ += dtSec;
            if (masterReconnectTimer_ >= 3.0f) {
                masterReconnectTimer_ = 0.0f;
                connectToMaster();
            }
        }
        return;
    }

    if (!masterRegistered_) {
        // Registration was rejected or the node was pruned: retry with a fresh
        // signed timestamp so transient rejections/stalls self-heal.
        masterRegisterRetryTimer_ += dtSec;
        if (masterRegisterRetryTimer_ >= 3.0f) {
            masterRegisterRetryTimer_ = 0.0f;
            sendMasterRegistration();
        }
        return;
    }

    masterHeartbeatTimer_ += dtSec;
    if (masterHeartbeatTimer_ >= 2.0f) {
        masterHeartbeatTimer_ = 0.0f;
        sendMasterHeartbeat();
    }
}

} // namespace chernobyl::server
