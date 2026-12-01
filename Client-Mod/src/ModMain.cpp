#include "LobbyLoadoutManager.hpp"
#include "LockFreeRingBuffer.hpp"
#include "LootAndLoadoutBridge.hpp"
#include "MovementController.hpp"
#include "NetworkPackets.hpp"
#include "RemotePlayerManager.hpp"
#include "SessionProtocol.hpp"

#ifdef USE_LIVE_DUMPER7_SDK
#include <Mod/CppUserModBase.hpp>
#include <Unreal/UObjectGlobals.hpp>
#else
#include "MockUE5SDK.hpp"
#endif

#include <enet/enet.h>

#ifdef _WIN32
#include <Windows.h>
#endif

#include <array>
#include <atomic>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <thread>

namespace chornobyl::client {

namespace {

[[nodiscard]] uint64_t currentUtcMs() noexcept {
    const auto now = std::chrono::system_clock::now().time_since_epoch();
    return static_cast<uint64_t>(std::chrono::duration_cast<std::chrono::milliseconds>(now).count());
}

} // namespace

class ChornobylRecallMod final : public RC::CppUserModBase {
public:
    ChornobylRecallMod() : RC::CppUserModBase() {
        ModName        = STR("ChornobylRecall");
        ModVersion     = STR("0.1.0");
        ModDescription = STR("Chornobyl: Recall Battle Royale Client Mod");
        ModAuthors     = STR("Chornobyl: Recall Contributors");
    }

    ~ChornobylRecallMod() override {
        stopNetworkThread();
    }

    void on_unreal_init() override {
        loadSessionToken();
#ifdef _WIN32
        parseLaunchArgs(GetCommandLineW());
#endif
        lobbyManager_.initializeLobbyStaging();
        startNetworkThread();
    }

    void on_update() override {
        const auto now = std::chrono::steady_clock::now();
        float dtSec = 0.016f;
        if (hasLastTick_) {
            dtSec = std::chrono::duration<float>(now - lastGameTick_).count();
        }
        lastGameTick_ = now;
        hasLastTick_  = true;

        // 1. Drain inbound network state from lock-free SPSC ring buffers on Game Thread
        const uint64_t nowUtcMs = currentUtcMs();

        TimestampedPlayerState playerState{};
        while (rxPlayerStates_.pop(playerState)) {
            if (playerState.packet.playerId == localPlayerId_.load(std::memory_order_relaxed)) {
                movement_.syncAuthoritativeStamina(playerState.packet.currentStamina);
            } else {
                remotePlayers_.onPlayerStateReceived(playerState.serverTimestampMs, playerState.packet);
            }
        }

        net::S2C_LootSpawnBatchPacket lootBatch{};
        while (rxLootBatches_.pop(lootBatch)) {
            lootBridge_.onLootSpawnBatch(lootBatch);
        }

        net::S2C_LootStateUpdatePacket lootUpdate{};
        while (rxLootUpdates_.pop(lootUpdate)) {
            lootBridge_.onLootStateUpdate(lootUpdate);
        }

        net::S2C_LoadoutSyncPacket loadoutSync{};
        while (rxLoadoutSyncs_.pop(loadoutSync)) {
            lootBridge_.onLoadoutSync(loadoutSync);
            lobbyManager_.reconcileFromServer(loadoutSync.loadout);
        }

        net::S2C_MatchStatePacket matchStatePkt{};
        while (rxMatchStates_.pop(matchStatePkt)) {
            if (currentMatchState_ == net::MatchState::Lobby &&
                matchStatePkt.state == net::MatchState::Active)
            {
                lobbyManager_.setAmbientSnowActive(false);
                currentMatchState_ = net::MatchState::Active;
            } else {
                currentMatchState_ = matchStatePkt.state;
            }
        }

        net::S2C_HitConfirmPacket hitConfirm{};
        while (rxHitConfirms_.pop(hitConfirm)) {
            // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Trigger hitmarker / elimination HUD event on Game Thread
            (void)hitConfirm;
        }

        net::S2C_EmissionZonePacket emissionZone{};
        while (rxEmissionZones_.pop(emissionZone)) {
            // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Update Emission Zone shader/HUD material parameter on Game Thread
            (void)emissionZone;
        }

        // 2. Step local Tactical Slide / Slide Cancel & Remote Player 50ms Snapshot Interpolation
#ifdef _WIN32
        const bool sprintKey = (GetAsyncKeyState(VK_LSHIFT) & 0x8000) != 0;
        const bool crouchKey = (GetAsyncKeyState(VK_LCONTROL) & 0x8000) != 0 || (GetAsyncKeyState('C') & 0x8000) != 0;
        const bool jumpKey   = (GetAsyncKeyState(VK_SPACE) & 0x8000) != 0;
        const bool interactKey = (GetAsyncKeyState('F') & 0x8000) != 0;
#else
        const bool sprintKey = false, crouchKey = false, jumpKey = false, interactKey = false;
#endif

        movement_.tick(dtSec, sprintKey, crouchKey, jumpKey);
        remotePlayers_.tickInterpolation(nowUtcMs);

        // 3. Enqueue local input packet for ENet network thread
        const auto& sample = movement_.latestSample();
        const net::C2S_PlayerInputPacket input{
            .inputSequence    = ++localInputSeq_,
            .clientTick       = localInputSeq_,
            .position         = sample.position,
            .velocity         = net::quantizeVelocity(sample.velocity.x, sample.velocity.y, sample.velocity.z),
            .yawQuantized     = net::quantizeYaw(sample.yawDeg),
            .pitchQuantized   = net::quantizePitch(sample.pitchDeg),
            .stanceFlags      = sample.stanceFlags,
            .currentStamina   = sample.currentStamina,
            .slidePhase       = sample.slidePhase,
            .equippedWeaponId = lootBridge_.localLoadout().primaryWeaponId,
        };
        (void)txInputs_.push(input);

        if (interactKey && !prevInteract_) {
            if (const uint32_t lootId = lootBridge_.findNearestInteractableLoot(sample.position); lootId != 0) {
                (void)txLootInteracts_.push(net::C2S_LootInteractPacket{
                    .lootInstanceId = lootId,
                    .clientTick     = localInputSeq_,
                });
            }
        }
        prevInteract_ = interactKey;
    }

private:
#ifdef _WIN32
    void parseLaunchArgs(const wchar_t* cmdLine) noexcept {
        if (cmdLine == nullptr) return;
        const std::wstring_view view(cmdLine);

        if (const std::size_t tokPos = view.find(L"-chornobyl_token="); tokPos != std::wstring_view::npos) {
            const std::size_t valStart = tokPos + 17;
            const std::size_t valEnd   = view.find(L' ', valStart);
            const std::wstring_view hex = view.substr(valStart, valEnd == std::wstring_view::npos ? std::wstring_view::npos : valEnd - valStart);
            if (hex.size() == sizeof(security::SessionIpcToken) * 2) {
                security::SessionIpcToken parsed{};
                auto* dst = reinterpret_cast<uint8_t*>(&parsed);
                auto hexVal = [](wchar_t c) noexcept -> uint8_t {
                    if (c >= L'0' && c <= L'9') return static_cast<uint8_t>(c - L'0');
                    if (c >= L'A' && c <= L'F') return static_cast<uint8_t>(10 + (c - L'A'));
                    if (c >= L'a' && c <= L'f') return static_cast<uint8_t>(10 + (c - L'a'));
                    return 0;
                };
                for (std::size_t i = 0; i < sizeof(parsed); ++i) {
                    dst[i] = static_cast<uint8_t>((hexVal(hex[i * 2]) << 4) | hexVal(hex[i * 2 + 1]));
                }
                if (parsed.magic == security::kSessionIpcMagic && parsed.version == security::kSessionIpcVersion) {
                    sessionToken_     = parsed;
                    hasLauncherToken_ = true;
                }
            }
        }

        if (const std::size_t srvPos = view.find(L"-chornobyl_server="); srvPos != std::wstring_view::npos) {
            const std::size_t valStart = srvPos + 18;
            const std::size_t valEnd   = view.find(L' ', valStart);
            const std::wstring_view srv = view.substr(valStart, valEnd == std::wstring_view::npos ? std::wstring_view::npos : valEnd - valStart);
            const std::size_t colon = srv.find(L':');
            if (colon != std::wstring_view::npos && colon < sessionToken_.serverIp.size()) {
                for (std::size_t i = 0; i < colon; ++i) {
                    sessionToken_.serverIp[i] = static_cast<char>(srv[i] & 0x7F);
                }
                sessionToken_.serverIp[colon] = '\0';
                uint32_t p = 0;
                for (std::size_t i = colon + 1; i < srv.size(); ++i) {
                    if (srv[i] >= L'0' && srv[i] <= L'9') {
                        p = p * 10 + static_cast<uint32_t>(srv[i] - L'0');
                    }
                }
                if (p > 0 && p <= 65535) sessionToken_.serverPort = p;
            }
        }
    }
#endif

    void loadSessionToken() noexcept {
#ifdef _WIN32
        HANDLE hMap = OpenFileMappingW(FILE_MAP_READ, FALSE, security::kSessionIpcMappingName);
        if (hMap != nullptr) {
            if (const void* view = MapViewOfFile(hMap, FILE_MAP_READ, 0, 0, sizeof(security::SessionIpcToken))) {
                security::SessionIpcToken tok{};
                std::memcpy(&tok, view, sizeof(tok));
                if (tok.magic == security::kSessionIpcMagic && tok.version == security::kSessionIpcVersion) {
                    sessionToken_ = tok;
                    hasLauncherToken_ = true;
                }
                UnmapViewOfFile(view);
            }
            CloseHandle(hMap);
        }
#endif
    }

    void startNetworkThread() {
        netRunning_.store(true, std::memory_order_relaxed);
        netThread_ = std::thread([this]() { networkLoop(); });
    }

    void stopNetworkThread() {
        netRunning_.store(false, std::memory_order_relaxed);
        if (netThread_.joinable()) {
            netThread_.join();
        }
    }

    void networkLoop() noexcept {
        if (enet_initialize() != 0) {
            return;
        }

        ENetHost* client = enet_host_create(nullptr, 1, net::kChannelCount, 0, 0);
        if (client == nullptr) {
            enet_deinitialize();
            return;
        }

        ENetAddress addr{};
        enet_address_set_host(&addr, hasLauncherToken_ ? sessionToken_.serverIp.data() : "127.0.0.1");
        addr.port = hasLauncherToken_ ? static_cast<enet_uint16>(sessionToken_.serverPort) : 7777;

        ENetPeer* peer = enet_host_connect(client, &addr, net::kChannelCount, 0);
        if (peer == nullptr) {
            enet_host_destroy(client);
            enet_deinitialize();
            return;
        }

        std::array<std::byte, net::kMaxPacketBytes> txBuf{};
        uint32_t txSeq = 0;

        while (netRunning_.load(std::memory_order_relaxed)) {
            ENetEvent ev{};
            while (enet_host_service(client, &ev, 2) > 0) {
                if (ev.type == ENET_EVENT_TYPE_CONNECT) {
                    const uint64_t nowMs = hasLauncherToken_ ? sessionToken_.timestampUtcMs : currentUtcMs();
                    const uint32_t bId   = hasLauncherToken_ ? sessionToken_.clientBuildId : 1;

                    net::C2S_HelloPacket hello{};
                    hello.protocolVersion       = net::kProtocolVersion;
                    hello.protocolBuildHash     = net::kProtocolBuildHash;
                    hello.clientBuildId         = bId;
                    hello.launchTimestampMs     = nowMs;
                    hello.moduleIntegrityDigest = sessionToken_.moduleDigest;
                    std::snprintf(hello.playerCallsign.data(), hello.playerCallsign.size(), "Stalker");

                    const std::size_t bytes = net::serializePacket(
                        txBuf, net::PacketType::C2S_Hello, net::NetworkChannel::Control, ++txSeq, currentUtcMs(), hello
                    );
                    if (bytes > 0) {
                        if (ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, ENET_PACKET_FLAG_RELIABLE)) {
                            enet_peer_send(peer, static_cast<enet_uint8>(net::NetworkChannel::Control), pkt);
                        }
                    }
                } else if (ev.type == ENET_EVENT_TYPE_RECEIVE) {
                    const std::span<const std::byte> dgram(
                        reinterpret_cast<const std::byte*>(ev.packet->data),
                        ev.packet->dataLength
                    );
                    if (const auto hdr = net::parseHeader(dgram)) {
                        switch (hdr->type) {
                            case net::PacketType::S2C_AuthChallenge:
                                if (const auto ch = net::parsePayload<net::S2C_AuthChallengePacket>(dgram, *hdr)) {
                                    net::C2S_AuthResponsePacket resp{};
                                    resp.challengeNonce    = ch->challengeNonce;
                                    resp.clientTimestampMs = currentUtcMs();
                                    resp.responseSignature = net::computeAuthChallengeResponse(
                                        ch->challengeNonce,
                                        ch->serverTimestampMs,
                                        sessionToken_.moduleDigest,
                                        sessionToken_.ephemeralSessionKey
                                    );
                                    const std::size_t bytes = net::serializePacket(
                                        txBuf, net::PacketType::C2S_AuthResponse, net::NetworkChannel::Control,
                                        ++txSeq, resp.clientTimestampMs, resp
                                    );
                                    if (bytes > 0) {
                                        if (ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, ENET_PACKET_FLAG_RELIABLE)) {
                                            enet_peer_send(peer, static_cast<enet_uint8>(net::NetworkChannel::Control), pkt);
                                        }
                                    }
                                }
                                break;
                            case net::PacketType::S2C_HandshakeAck:
                                if (const auto ack = net::parsePayload<net::S2C_HandshakeAckPacket>(dgram, *hdr)) {
                                    if (ack->status == net::HandshakeStatus::Accepted) {
                                        localPlayerId_.store(ack->assignedPlayerId, std::memory_order_relaxed);
                                        remotePlayers_.setLocalPlayerId(ack->assignedPlayerId);
                                    }
                                }
                                break;
                            case net::PacketType::S2C_PlayerState:
                                if (const auto st = net::parsePayload<net::S2C_PlayerStatePacket>(dgram, *hdr)) {
                                    (void)rxPlayerStates_.push(TimestampedPlayerState{hdr->timestampMs, *st});
                                }
                                break;
                            case net::PacketType::S2C_HitConfirm:
                                if (const auto hc = net::parsePayload<net::S2C_HitConfirmPacket>(dgram, *hdr)) {
                                    (void)rxHitConfirms_.push(*hc);
                                }
                                break;
                            case net::PacketType::S2C_EmissionZone:
                                if (const auto ez = net::parsePayload<net::S2C_EmissionZonePacket>(dgram, *hdr)) {
                                    (void)rxEmissionZones_.push(*ez);
                                }
                                break;
                            case net::PacketType::S2C_LootSpawnBatch:
                                if (const auto batch = net::parsePayload<net::S2C_LootSpawnBatchPacket>(dgram, *hdr)) {
                                    (void)rxLootBatches_.push(*batch);
                                }
                                break;
                            case net::PacketType::S2C_LootStateUpdate:
                                if (const auto upd = net::parsePayload<net::S2C_LootStateUpdatePacket>(dgram, *hdr)) {
                                    (void)rxLootUpdates_.push(*upd);
                                }
                                break;
                            case net::PacketType::S2C_LoadoutSync:
                                if (const auto sync = net::parsePayload<net::S2C_LoadoutSyncPacket>(dgram, *hdr)) {
                                    (void)rxLoadoutSyncs_.push(*sync);
                                }
                                break;
                            case net::PacketType::S2C_MatchState:
                                if (const auto ms = net::parsePayload<net::S2C_MatchStatePacket>(dgram, *hdr)) {
                                    (void)rxMatchStates_.push(*ms);
                                }
                                break;
                            default:
                                break;
                        }
                    }
                    enet_packet_destroy(ev.packet);
                }
            }

            // Drain outbound queues -> ENet
            net::C2S_PlayerInputPacket outInput{};
            while (txInputs_.pop(outInput)) {
                const std::size_t bytes = net::serializePacket(
                    txBuf, net::PacketType::C2S_PlayerInput, net::NetworkChannel::Movement, ++txSeq, currentUtcMs(), outInput
                );
                if (bytes > 0) {
                    if (ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, 0)) {
                        enet_peer_send(peer, static_cast<enet_uint8>(net::NetworkChannel::Movement), pkt);
                    }
                }
            }

            net::C2S_LootInteractPacket outLoot{};
            while (txLootInteracts_.pop(outLoot)) {
                const std::size_t bytes = net::serializePacket(
                    txBuf, net::PacketType::C2S_LootInteract, net::NetworkChannel::Gameplay, ++txSeq, currentUtcMs(), outLoot
                );
                if (bytes > 0) {
                    if (ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, ENET_PACKET_FLAG_RELIABLE)) {
                        enet_peer_send(peer, static_cast<enet_uint8>(net::NetworkChannel::Gameplay), pkt);
                    }
                }
            }
        }

        enet_peer_disconnect_now(peer, 0);
        enet_host_destroy(client);
        enet_deinitialize();
    }

    struct TimestampedPlayerState {
        uint64_t                   serverTimestampMs = 0;
        net::S2C_PlayerStatePacket packet{};
    };

    MovementController    movement_{};
    RemotePlayerManager   remotePlayers_{};
    LootAndLoadoutBridge  lootBridge_{};
    LobbyLoadoutManager   lobbyManager_{};
    net::MatchState       currentMatchState_ = net::MatchState::Lobby;

    LockFreeRingBuffer<TimestampedPlayerState, 256>         rxPlayerStates_{};
    LockFreeRingBuffer<net::S2C_LootSpawnBatchPacket, 32>   rxLootBatches_{};
    LockFreeRingBuffer<net::S2C_LootStateUpdatePacket, 128> rxLootUpdates_{};
    LockFreeRingBuffer<net::S2C_LoadoutSyncPacket, 32>      rxLoadoutSyncs_{};
    LockFreeRingBuffer<net::S2C_MatchStatePacket, 16>       rxMatchStates_{};
    LockFreeRingBuffer<net::S2C_HitConfirmPacket, 64>       rxHitConfirms_{};
    LockFreeRingBuffer<net::S2C_EmissionZonePacket, 16>     rxEmissionZones_{};
    LockFreeRingBuffer<net::C2S_PlayerInputPacket, 64>      txInputs_{};
    LockFreeRingBuffer<net::C2S_LootInteractPacket, 16>     txLootInteracts_{};

    security::SessionIpcToken sessionToken_{};
    bool                      hasLauncherToken_ = false;
    std::atomic<bool>         netRunning_{false};
    std::atomic<uint16_t>     localPlayerId_{net::kInvalidPlayerId};
    std::thread               netThread_{};
    uint32_t                  localInputSeq_ = 0;
    bool                      prevInteract_  = false;
    bool                      hasLastTick_   = false;
    std::chrono::steady_clock::time_point lastGameTick_{};
};

} // namespace chornobyl::client

extern "C" {
__declspec(dllexport) RC::CppUserModBase* start_mod() {
    return new chornobyl::client::ChornobylRecallMod();
}

__declspec(dllexport) void uninstall_mod(RC::CppUserModBase* mod) {
    delete mod;
}
}
