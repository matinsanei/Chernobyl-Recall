#include "ServerCore.hpp"

#include <enet/enet.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>

namespace chornobyl::server {

using namespace chornobyl::collision; // Allow bare collision:: names (Vec3f, etc.)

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

    lootManager_.initializeMapLoot(currentUtcMs(), 240);
    spatialWorld_.generateTestArena();
    // Snap all pre-spawned loot items to actual terrain/floor height
    // (exposed through LootManager's internal array — snapping is done
    //  via the public snap API for each item at init time)
    lootManager_.snapLootToSurfaces([this](collision::Vec3f p) noexcept {
        return spatialWorld_.snapToSurface(p);
    });
    std::printf("[ServerCore] Listening on UDP 0.0.0.0:%u (%uHz, %zu channels, %zu loot items, %u BVH nodes).\n",
                config_.port, config_.tickRateHz, net::kChannelCount,
                lootManager_.activeLootCount(), spatialWorld_.bvhNodeCount());
    return true;
}

void ServerCore::shutdown() noexcept {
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
    ++tickCounter_;
    pollNetworkEvents();
    stepMatchLifecycle();
    stepStaminaAndZone(dtSec);

    if (matchState_ == net::MatchState::Active) {
        emission_.step(dtSec);
        emissionBroadcastAccum_ += dtSec;
        if (emissionBroadcastAccum_ >= 1.0f) {
            emissionBroadcastAccum_ = 0.0f;
            broadcastEmissionZone();
        }
    }

    broadcastPlayerStates();
    enet_host_flush(host_);
}

void ServerCore::pollNetworkEvents() noexcept {
    ENetEvent event{};
    while (enet_host_service(host_, &event, 0) > 0) {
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
                handleDisconnect(event.peer);
                break;

            case ENET_EVENT_TYPE_NONE:
            default:
                break;
        }
    }
}

void ServerCore::handleDisconnect(ENetPeer* peer) noexcept {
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

    if (header.type == net::PacketType::C2S_Handshake) {
        handleHandshake(peer, header, datagram);
        return;
    }

    PlayerSlot* player = findPlayerByPeer(peer);
    if (player == nullptr || !player->authenticated) {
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
        default:
            break;
    }
}

void ServerCore::handleHandshake(
    ENetPeer* peer,
    const net::PacketHeader& header,
    std::span<const std::byte> datagram) noexcept
{
    const auto payloadOpt = net::parsePayload<net::C2S_HandshakePacket>(datagram, header);
    if (!payloadOpt.has_value()) {
        return;
    }
    const net::C2S_HandshakePacket& req = *payloadOpt;

    const uint64_t nowMs = currentUtcMs();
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
        req.clientBuildId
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

    ack.assignedPlayerId = slot->playerId;
    sendPacket(peer, net::PacketType::S2C_HandshakeAck, net::NetworkChannel::Control, ack);
    sendInitialLootToPeer(peer);
    sendLoadoutSync(*slot);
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
    const net::HeartbeatPacket reply{
        .clientTimeMs   = payloadOpt->clientTimeMs,
        .challengeNonce = payloadOpt->challengeNonce,
        .responseDigest = net::computeHeartbeatResponse(0, payloadOpt->challengeNonce, payloadOpt->clientTimeMs),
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

    if (input.inputSequence <= player.lastInputSeq && player.lastInputSeq != 0) {
        return;
    }

    const uint64_t nowMs = currentUtcMs();
    if (player.lastTransformTimeMs > 0 && player.lastInputSeq > 0) {
        const float dtSec = std::max(0.016f, static_cast<float>(nowMs - player.lastTransformTimeMs) / 1000.0f);
        const float maxDelta = config_.maxSpeedCmPerSec * dtSec + 300.0f;
        if (distanceSquared3D(player.position, input.position) > maxDelta * maxDelta) {
            ++player.speedViolations;
            return;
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
    player.position            = input.position;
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

    constexpr float kHitRadiusCmSq = 90.0f * 90.0f;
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

        const float toTargetX = target.position.x - shot.muzzleOrigin.x;
        const float toTargetY = target.position.y - shot.muzzleOrigin.y;
        const float toTargetZ = target.position.z - shot.muzzleOrigin.z;
        const float proj = toTargetX * shot.aimDirection.x + toTargetY * shot.aimDirection.y + toTargetZ * shot.aimDirection.z;
        if (proj < 0.0f) {
            continue;
        }

        const float closestX = shot.muzzleOrigin.x + shot.aimDirection.x * proj;
        const float closestY = shot.muzzleOrigin.y + shot.aimDirection.y * proj;
        const float closestZ = shot.muzzleOrigin.z + shot.aimDirection.z * proj;
        const float dx = target.position.x - closestX;
        const float dy = target.position.y - closestY;
        const float dz = target.position.z - closestZ;

        if ((dx * dx + dy * dy + dz * dz) <= kHitRadiusCmSq) {
            // Wall-occlusion check via BVH raycaster before confirming the hit
            const collision::Vec3f muzzle{shot.muzzleOrigin.x, shot.muzzleOrigin.y, shot.muzzleOrigin.z};
            const collision::Vec3f targetPt{target.position.x, target.position.y, target.position.z};
            if (!spatialWorld_.validateShotLineOfSight(muzzle, targetPt, weaponPen)) {
                continue; // Blocked by wall
            }

            constexpr uint16_t kBaseDamage = 35;
            const uint16_t applied = std::min<uint16_t>(kBaseDamage, target.health);
            target.health = static_cast<uint8_t>(target.health - applied);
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
        if (player.health == 0) {
            player.alive = false;
            player.stanceFlags |= net::FLAG_DEAD;
            if (alivePlayers_ > 0) {
                --alivePlayers_;
            }
        }
    }
}

void ServerCore::broadcastPlayerStates() noexcept {
    if (activePlayers_ == 0) {
        return;
    }

    for (const auto& src : players_) {
        if (!src.active || !src.authenticated) {
            continue;
        }

        const net::S2C_PlayerStatePacket state{
            .playerId         = src.playerId,
            .stanceFlags      = src.stanceFlags,
            .lastAckedInput   = src.lastInputSeq,
            .position         = src.position,
            .velocity         = src.velocity,
            .yawQuantized     = src.yawQuantized,
            .pitchQuantized   = src.pitchQuantized,
            .currentStamina   = src.currentStamina,
            .health           = src.health,
            .radiation        = src.radiation,
            .slidePhase       = src.slidePhase,
            .equippedWeaponId = src.equippedWeaponId,
        };
        broadcastPacket(net::PacketType::S2C_PlayerState, net::NetworkChannel::Movement, state);
    }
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
    const uint16_t id = slot.playerId;
    slot = PlayerSlot{};
    slot.playerId = id;
}

} // namespace chornobyl::server
