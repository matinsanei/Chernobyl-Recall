#include "TestHarness.hpp"
#include "NetworkPackets.hpp"
#include "ServerCore.hpp"

#include <enet/enet.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <span>
#include <thread>

using namespace chernobyl::net;
using namespace chernobyl::server;

namespace net = chernobyl::net;

namespace {

[[nodiscard]] uint64_t nowUtcMs() noexcept {
    return static_cast<uint64_t>(
        std::chrono::duration_cast<std::chrono::milliseconds>(
            std::chrono::system_clock::now().time_since_epoch()).count());
}

/// Must mirror ServerCore's key derivation so the loopback test authenticates.
[[nodiscard]] std::array<uint8_t, 32> expectedAuthKey() noexcept {
    std::array<uint8_t, 32> key{};
    if (const char* env = std::getenv("CHERNOBYL_SERVER_KEY")) {
        const std::size_t len = std::min<std::size_t>(std::strlen(env), key.size());
        std::memcpy(key.data(), env, len);
    } else {
        constexpr const char kDevKey[] = "Chernobyl_Local_Dev_Loopback_Key";
        std::memcpy(key.data(), kDevKey, sizeof(kDevKey) - 1);
    }
    return key;
}

struct TestClient {
    ENetHost*  host       = nullptr;
    ENetPeer*  peer       = nullptr;
    uint16_t   assignedId = kInvalidPlayerId;
    bool       authed     = false;
    uint32_t   txSeq      = 0;
    uint32_t   inputSeq   = 0;
    std::array<bool, kMaxLobbyPlayers> seenPlayer{};
    uint32_t   lastBatchSeq = 0;
    int        batches      = 0;
    int        pongs        = 0;
    int        stats        = 0;
    uint64_t   pongEchoMs   = 0;
    uint64_t   lastInputMs  = 0;
    uint64_t   lastAckMs    = 0;
    Vec3f      spawn{};
    std::array<uint8_t, 32> key{};
    std::array<uint8_t, 32> digest{};
    std::array<std::byte, kMaxPacketBytes> txBuf{};

    void send(net::PacketType type, net::NetworkChannel channel, const auto& payload, bool reliable) {
        const std::size_t bytes = serializePacket(txBuf, type, channel, ++txSeq, nowUtcMs(), payload);
        if (bytes == 0) {
            return;
        }
        const enet_uint32 flags = static_cast<enet_uint32>(reliable ? ENET_PACKET_FLAG_RELIABLE : 0);
        if (ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, flags)) {
            if (enet_peer_send(peer, static_cast<enet_uint8>(channel), pkt) != 0) {
                enet_packet_destroy(pkt);
            }
        }
    }

    void handleReceive(ENetPacket* packet) {
        const std::span<const std::byte> dgram(
            reinterpret_cast<const std::byte*>(packet->data), packet->dataLength);

        if (const auto hdr = parseHeader(dgram)) {
            switch (hdr->type) {
                case net::PacketType::S2C_AuthChallenge:
                    if (const auto challenge = parsePayload<net::S2C_AuthChallengePacket>(dgram, *hdr)) {
                        net::C2S_AuthResponsePacket response{};
                        response.challengeNonce    = challenge->challengeNonce;
                        response.clientTimestampMs = nowUtcMs();
                        response.responseSignature = computeAuthChallengeResponse(
                            challenge->challengeNonce, challenge->serverTimestampMs, digest, key);
                        send(net::PacketType::C2S_AuthResponse, net::NetworkChannel::Control, response, true);
                    }
                    break;

                case net::PacketType::S2C_HandshakeAck:
                    if (const auto ack = parsePayload<net::S2C_HandshakeAckPacket>(dgram, *hdr)) {
                        if (ack->status == net::HandshakeStatus::Accepted) {
                            authed     = true;
                            assignedId = ack->assignedPlayerId;
                        }
                    }
                    break;

                case net::PacketType::S2C_PlayerStateBatch:
                    if (const auto batch = parsePlayerStateBatch(dgram, *hdr)) {
                        std::array<net::S2C_PlayerStatePacket, kSnapshotBatchMaxEntries> entries{};
                        const std::size_t count = extractPlayerStateBatchEntries(*batch, entries);
                        for (std::size_t i = 0; i < count; ++i) {
                            if (entries[i].playerId < kMaxLobbyPlayers) {
                                seenPlayer[entries[i].playerId] = true;
                            }
                        }
                        lastBatchSeq = batch->header.snapshotSeq;
                        ++batches;

                        const uint64_t ackNow = nowUtcMs();
                        if (ackNow - lastAckMs >= 100) {
                            lastAckMs = ackNow;
                            const net::C2S_ClientAckPacket ack{
                                .ackedSnapshotSeq = batch->header.snapshotSeq,
                                .rttMs            = 0,
                                .jitterMs         = 0,
                                .lossPermille     = 0,
                                .reserved         = 0,
                            };
                            send(net::PacketType::C2S_ClientAck, net::NetworkChannel::Movement, ack, false);
                        }
                    }
                    break;

                case net::PacketType::S2C_NetworkPong:
                    if (const auto pong = parsePayload<net::S2C_NetworkPongPacket>(dgram, *hdr)) {
                        pongEchoMs = pong->clientSendMs;
                        ++pongs;
                    }
                    break;

                case net::PacketType::S2C_NetStats:
                    if (parsePayload<net::S2C_NetStatsPacket>(dgram, *hdr).has_value()) {
                        ++stats;
                    }
                    break;

                default:
                    break;
            }
        }
        enet_packet_destroy(packet);
    }

    void service() {
        ENetEvent event{};
        while (enet_host_service(host, &event, 1) > 0) {
            if (event.type == ENET_EVENT_TYPE_CONNECT) {
                net::C2S_HelloPacket hello{};
                hello.protocolVersion       = kProtocolVersion;
                hello.protocolBuildHash     = kProtocolBuildHash;
                hello.clientBuildId         = 1;
                hello.launchTimestampMs     = nowUtcMs();
                hello.moduleIntegrityDigest = digest;
                std::memcpy(hello.playerCallsign.data(), "TestBot", 7);
                send(net::PacketType::C2S_Hello, net::NetworkChannel::Control, hello, true);
            } else if (event.type == ENET_EVENT_TYPE_RECEIVE) {
                handleReceive(event.packet);
            }
        }
    }
};

} // namespace

int main() {
    ServerConfig cfg{};
    cfg.port                     = 17989;
    cfg.minPlayersToStart        = 2;
    cfg.packetsPerSecPerClient   = 120;
    cfg.packetBurstPerClient     = 240;
    cfg.allowDevLoopback         = true;
    cfg.netStatsIntervalMs       = 250;

    auto server = std::make_unique<ServerCore>(cfg);
    CH_EXPECT_TRUE(server->initialize());

    std::array<TestClient, 2> clients{};
    clients[0].spawn = Vec3f{100.0f, 0.0f, 0.0f};
    clients[1].spawn = Vec3f{600.0f, 0.0f, 0.0f};

    for (auto& client : clients) {
        client.host = enet_host_create(nullptr, 1, kChannelCount, 0, 0);
        CH_EXPECT_TRUE(client.host != nullptr);
        client.key = expectedAuthKey();

        ENetAddress address{};
        enet_address_set_host(&address, "127.0.0.1");
        address.port = cfg.port;
        client.peer = enet_host_connect(client.host, &address, kChannelCount, 0);
        CH_EXPECT_TRUE(client.peer != nullptr);
    }

    auto pump = [&](int iterations) {
        for (int i = 0; i < iterations; ++i) {
            for (auto& client : clients) {
                client.service();
            }
            server->tick(1.0f / 60.0f);
            for (auto& client : clients) {
                if (client.authed && (nowUtcMs() - client.lastInputMs) >= 8) {
                    client.lastInputMs = nowUtcMs();
                    net::C2S_PlayerInputPacket input{};
                    input.inputSequence = ++client.inputSeq;
                    input.clientTick    = client.inputSeq;
                    input.position      = client.spawn;
                    input.stanceFlags   = net::FLAG_GROUNDED;
                    client.send(net::PacketType::C2S_PlayerInput, net::NetworkChannel::Movement, input, false);
                }
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
    };

    // --- 3-way challenge/response authentication ---
    pump(200);
    CH_EXPECT_TRUE(clients[0].authed);
    CH_EXPECT_TRUE(clients[1].authed);
    CH_EXPECT_TRUE(clients[0].assignedId != clients[1].assignedId);
    CH_EXPECT_TRUE(clients[0].assignedId < kMaxLobbyPlayers);
    CH_EXPECT_TRUE(clients[1].assignedId < kMaxLobbyPlayers);

    // --- Batched snapshot replication is relevance-addressed and bidirectional ---
    pump(120);
    CH_EXPECT_TRUE(clients[0].batches > 0);
    CH_EXPECT_TRUE(clients[1].batches > 0);
    CH_EXPECT_TRUE(clients[0].lastBatchSeq > 0);
    CH_EXPECT_TRUE(clients[0].seenPlayer[clients[1].assignedId]);
    CH_EXPECT_TRUE(clients[1].seenPlayer[clients[0].assignedId]);

    // --- Client acks land on the authoritative slot ---
    const PlayerSlot* slotA = server->getPlayerSlot(clients[0].assignedId);
    const PlayerSlot* slotB = server->getPlayerSlot(clients[1].assignedId);
    CH_EXPECT_TRUE(slotA != nullptr);
    CH_EXPECT_TRUE(slotB != nullptr);
    if (slotA != nullptr) {
        CH_EXPECT_TRUE(slotA->lastAckedSnapshotSeq > 0);
        CH_EXPECT_TRUE(slotA->snapshotsSent > 0);
        CH_EXPECT_TRUE(slotA->rtt.hasSample() || slotA->snapshotsSent > 0);
    }

    // --- Ping/Pong RTT probe echoes the client timestamp ---
    const uint64_t pingSentMs = nowUtcMs();
    clients[0].send(net::PacketType::C2S_NetworkPing, net::NetworkChannel::Control,
                    net::C2S_NetworkPingPacket{.clientSendMs = pingSentMs, .clientTick = 0}, false);
    pump(10);
    CH_EXPECT_TRUE(clients[0].pongs > 0);
    CH_EXPECT_EQ(clients[0].pongEchoMs, pingSentMs);

    // --- Per-peer token bucket drops datagram floods ---
    for (int i = 0; i < 500; ++i) {
        clients[0].send(net::PacketType::C2S_NetworkPing, net::NetworkChannel::Control,
                        net::C2S_NetworkPingPacket{.clientSendMs = nowUtcMs(), .clientTick = 0}, false);
    }
    enet_host_flush(clients[0].host);
    pump(20);
    if (slotA != nullptr) {
        CH_EXPECT_TRUE(slotA->droppedDatagrams > 0);
    }

    // --- NetStats reaches the client (connection-quality telemetry) ---
    pump(30);
    CH_EXPECT_TRUE(clients[0].stats > 0);
    CH_EXPECT_TRUE(clients[1].stats > 0);

    for (auto& client : clients) {
        if (client.peer != nullptr) {
            enet_peer_disconnect_now(client.peer, 0);
        }
        if (client.host != nullptr) {
            enet_host_destroy(client.host);
        }
    }
    server->shutdown();

    CH_TEST_SUMMARY("TestNetcodeLoopback");
}
