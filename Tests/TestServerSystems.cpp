#include "TestHarness.hpp"
#include "LootManager.hpp"
#include "ServerCore.hpp"

#include <enet/enet.h>

#include <array>
#include <chrono>
#include <cstring>
#include <memory>
#include <thread>

using namespace chornobyl::server;
using namespace chornobyl::net;

namespace {

[[nodiscard]] uint64_t nowUtcMs() noexcept {
    return static_cast<uint64_t>(
        std::chrono::duration_cast<std::chrono::milliseconds>(
            std::chrono::system_clock::now().time_since_epoch()
        ).count()
    );
}

[[nodiscard]] std::array<uint8_t, 32> devAuthKey() noexcept {
    std::array<uint8_t, 32> key{};
    constexpr const char kDevKey[] = "Chornobyl_Local_Dev_Loopback_Key";
    std::memcpy(key.data(), kDevKey, sizeof(kDevKey) - 1);
    return key;
}

} // namespace

int main() {
    // -----------------------------------------------------------------------
    // Task 10: Emission Zone Shrinking & Lifecycle Progression
    // -----------------------------------------------------------------------
    {
        EmissionZoneManager ez;
        ez.reset();
        CH_EXPECT_EQ(static_cast<uint8_t>(ez.state), static_cast<uint8_t>(EmissionState::Waiting));
        const float initialR = ez.currentRadius;

        for (int i = 0; i < 40 * 60; ++i) {
            ez.step(1.0f / 60.0f);
        }
        CH_EXPECT_TRUE(ez.currentRadius < initialR);
    }

    // -----------------------------------------------------------------------
    // Task 11: Loot Concurrency / Duplication Prevention
    // -----------------------------------------------------------------------
    {
        auto loot = std::make_unique<LootManager>();
        loot->initializeMapLoot(999ULL, 50);

        S2C_LootSpawnBatchPacket batch{};
        CH_EXPECT_TRUE(loot->buildSpawnBatch(0, 0, batch));
        CH_EXPECT_TRUE(batch.itemCount > 0);

        const WorldLootItem& target = batch.items[0];
        const Vec3f playerPos{target.x, target.y, target.z};

        PlayerLoadout p1Loadout{};
        PlayerLoadout p2Loadout{};

        CH_EXPECT_TRUE(loot->validateAndPickup(target.lootInstanceId, playerPos, true, p1Loadout));
        CH_EXPECT_FALSE(loot->validateAndPickup(target.lootInstanceId, playerPos, true, p2Loadout));

        const WorldLootItem& second = batch.items[1];
        CH_EXPECT_FALSE(loot->validateAndPickup(second.lootInstanceId, {second.x + 1000.0f, second.y, second.z}, true, p2Loadout));
        CH_EXPECT_FALSE(loot->validateAndPickup(second.lootInstanceId, {second.x, second.y, second.z}, false, p2Loadout));
    }

    // -----------------------------------------------------------------------
    // Task 9 & 10: Authoritative Speed-Hack, Jitter, Slide-Cancel & Anti-Camp
    // -----------------------------------------------------------------------
    {
        ServerConfig cfg{};
        cfg.port                 = 17998;
        cfg.minPlayersToStart    = 1;     // Allow match to enter Active state with 1 test client
        cfg.antiCampThresholdSec = 0.5f;  // Fast threshold for deterministic test
        cfg.antiCampDamagePerSec = 20.0f; // Fast radiation pocket damage
        auto server = std::make_unique<ServerCore>(cfg);
        CH_EXPECT_TRUE(server->initialize());

        ENetHost* client = enet_host_create(nullptr, 1, kChannelCount, 0, 0);
        CH_EXPECT_TRUE(client != nullptr);

        ENetAddress addr{};
        enet_address_set_host(&addr, "127.0.0.1");
        addr.port = cfg.port;
        ENetPeer* peer = enet_host_connect(client, &addr, kChannelCount, 0);
        CH_EXPECT_TRUE(peer != nullptr);

        std::array<std::byte, kMaxPacketBytes> txBuf{};
        std::array<uint8_t, 32> digest{};
        uint16_t assignedId = kInvalidPlayerId;
        bool authed = false;
        uint32_t txSeq = 0;

        for (int i = 0; i < 60 && !authed; ++i) {
            ENetEvent ev{};
            while (enet_host_service(client, &ev, 2) > 0) {
                if (ev.type == ENET_EVENT_TYPE_CONNECT) {
                    C2S_HelloPacket hello{};
                    hello.protocolVersion   = kProtocolVersion;
                    hello.protocolBuildHash = kProtocolBuildHash;
                    hello.launchTimestampMs = nowUtcMs();
                    hello.moduleIntegrityDigest = digest;
                    const std::size_t n = serializePacket(txBuf, PacketType::C2S_Hello, NetworkChannel::Control, ++txSeq, nowUtcMs(), hello);
                    enet_peer_send(peer, 0, enet_packet_create(txBuf.data(), n, ENET_PACKET_FLAG_RELIABLE));
                } else if (ev.type == ENET_EVENT_TYPE_RECEIVE) {
                    const std::span<const std::byte> dg(reinterpret_cast<const std::byte*>(ev.packet->data), ev.packet->dataLength);
                    if (const auto hdr = parseHeader(dg)) {
                        if (hdr->type == PacketType::S2C_AuthChallenge) {
                            if (const auto ch = parsePayload<S2C_AuthChallengePacket>(dg, *hdr)) {
                                C2S_AuthResponsePacket resp{};
                                resp.challengeNonce    = ch->challengeNonce;
                                resp.clientTimestampMs = nowUtcMs();
                                resp.responseSignature = computeAuthChallengeResponse(ch->challengeNonce, ch->serverTimestampMs, digest, devAuthKey());
                                const std::size_t n = serializePacket(txBuf, PacketType::C2S_AuthResponse, NetworkChannel::Control, ++txSeq, nowUtcMs(), resp);
                                enet_peer_send(peer, 0, enet_packet_create(txBuf.data(), n, ENET_PACKET_FLAG_RELIABLE));
                            }
                        } else if (hdr->type == PacketType::S2C_HandshakeAck) {
                            if (const auto ack = parsePayload<S2C_HandshakeAckPacket>(dg, *hdr)) {
                                if (ack->status == HandshakeStatus::Accepted) {
                                    authed     = true;
                                    assignedId = ack->assignedPlayerId;
                                }
                            }
                        }
                    }
                    enet_packet_destroy(ev.packet);
                }
            }
            server->tick(1.0f / 60.0f);
        }

        CH_EXPECT_TRUE(authed);
        const PlayerSlot* slot = server->getPlayerSlot(assignedId);
        CH_EXPECT_TRUE(slot != nullptr);

        auto sendInputAndTick = [&](uint32_t seq, Vec3f pos, uint16_t flags) {
            C2S_PlayerInputPacket in{};
            in.inputSequence = seq;
            in.clientTick    = seq;
            in.position      = pos;
            in.stanceFlags   = flags;
            const std::size_t n = serializePacket(txBuf, PacketType::C2S_PlayerInput, NetworkChannel::Movement, ++txSeq, nowUtcMs(), in);
            enet_peer_send(peer, static_cast<enet_uint8>(NetworkChannel::Movement), enet_packet_create(txBuf.data(), n, 0));
            enet_host_flush(client);
            std::this_thread::sleep_for(std::chrono::milliseconds(18));
            server->tick(1.0f / 60.0f);
        };

        // 1. Valid movement + Jitter tolerance (100ms sleep -> valid 150cm move, zero speed violations)
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
        sendInputAndTick(1, {150.0f, 0.0f, 0.0f}, FLAG_GROUNDED | FLAG_SPRINTING);
        CH_EXPECT_EQ(slot->speedViolations, 0U);
        CH_EXPECT_NEAR(slot->position.x, 150.0f, 0.5);

        // 2. Teleport / Speed-hack: counted, but accepted only as a clamped max-speed step
        sendInputAndTick(2, {50150.0f, 0.0f, 0.0f}, FLAG_GROUNDED | FLAG_SPRINTING);
        CH_EXPECT_EQ(slot->speedViolations, 1U);
        CH_EXPECT_TRUE(slot->position.x > 150.0f);  // moved...
        CH_EXPECT_TRUE(slot->position.x < 1000.0f); // ...but nowhere near the teleport target

        // 3. Stamina-gated Slide & Slide-Cancel enforcement
        sendInputAndTick(3, {160.0f, 0.0f, 0.0f}, FLAG_GROUNDED | FLAG_SLIDING);
        CH_EXPECT_TRUE((slot->stanceFlags & FLAG_SLIDING) != 0);
        CH_EXPECT_TRUE(slot->currentStamina <= static_cast<uint8_t>(100 - kSlideStaminaCost));

        sendInputAndTick(4, {170.0f, 0.0f, 0.0f}, FLAG_GROUNDED | FLAG_SLIDE_CANCEL);
        CH_EXPECT_TRUE((slot->stanceFlags & FLAG_SLIDE_CANCEL) != 0);
        CH_EXPECT_TRUE(slot->currentStamina <= static_cast<uint8_t>(100 - kSlideStaminaCost - kSlideCancelStaminaCost));

        // Exhaust stamina via repeated slides until server strips FLAG_SLIDING
        uint32_t seq = 5;
        for (int s = 0; s < 10; ++s) {
            sendInputAndTick(seq++, {170.0f + static_cast<float>(s), 0.0f, 0.0f}, FLAG_GROUNDED);
            sendInputAndTick(seq++, {170.0f + static_cast<float>(s), 0.0f, 0.0f}, FLAG_GROUNDED | FLAG_SLIDING);
        }
        CH_EXPECT_TRUE((slot->stanceFlags & FLAG_SLIDING) == 0); // Stripped when stamina < 18

        // 4. Anti-camping stationary tracker & radiation pocket damage
        for (int t = 0; t < 90; ++t) { // 1.5s > 0.5s antiCampThresholdSec
            server->tick(1.0f / 60.0f);
        }
        CH_EXPECT_TRUE(slot->campingFlagged);
        CH_EXPECT_TRUE(slot->health < 100);

        enet_peer_disconnect_now(peer, 0);
        enet_host_destroy(client);
        server->shutdown();
    }

    CH_TEST_SUMMARY("TestServerSystems");
}
