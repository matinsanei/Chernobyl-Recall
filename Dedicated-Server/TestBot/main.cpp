#include "NetworkPackets.hpp"
#include "SpatialWorld.hpp"
#include "WorldCollision.hpp"

#include <enet/enet.h>

#include <array>
#include <chrono>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>
#include <vector>

namespace {

namespace net       = chornobyl::net;
namespace server    = chornobyl::server;
namespace collision = chornobyl::collision;

// Pull in all names from net and server for packet types / constants
using namespace chornobyl::net;
using namespace chornobyl::server;
// chornobyl::collision::Vec3f is accessed via collision:: alias below to avoid ambiguity with net::Vec3f.

struct BotClient {
    ENetHost* host          = nullptr;
    ENetPeer* peer          = nullptr;
    uint16_t  id            = 0;
    uint16_t  assignedId    = kInvalidPlayerId;
    bool      connected     = false;
    bool      authenticated = false;
    uint32_t  inputSeq      = 0;
    uint32_t  txSeq         = 0;
    net::Vec3f pos{0.0f, 0.0f, 0.0f};
    float     yawDeg        = 0.0f;
};

[[nodiscard]] uint64_t currentUtcMs() noexcept {
    const auto now = std::chrono::system_clock::now().time_since_epoch();
    return static_cast<uint64_t>(std::chrono::duration_cast<std::chrono::milliseconds>(now).count());
}

void sendHandshake(BotClient& bot, std::array<std::byte, kMaxPacketBytes>& txBuf) noexcept {
    const uint64_t nowMs = currentUtcMs();
    const uint64_t nonce = 0x100000ULL + bot.id;

    C2S_HandshakePacket req{};
    req.clientBuildId      = 1;
    req.clientTickRate     = 60;
    req.timestampUtcMs     = nowMs;
    req.sessionNonce       = nonce;
    req.dynamicSessionHash = computeDynamicSessionHash(nowMs, nonce, req.clientBuildId);
    std::snprintf(req.playerCallsign.data(), req.playerCallsign.size(), "Bot_%03u", bot.id);

    const std::size_t bytes = serializePacket(
        txBuf, PacketType::C2S_Handshake, NetworkChannel::Control, ++bot.txSeq, nowMs, req
    );
    if (bytes > 0) {
        ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, ENET_PACKET_FLAG_RELIABLE);
        if (pkt != nullptr) {
            enet_peer_send(bot.peer, static_cast<enet_uint8>(NetworkChannel::Control), pkt);
        }
    }
}

// ---------------------------------------------------------------------------
// Standalone BVH wall-occlusion unit test (no server needed)
// ---------------------------------------------------------------------------
[[nodiscard]] bool runWallOcclusionTest() noexcept {
    SpatialWorld world;
    world.generateTestArena();

    if (!world.isLoaded()) {
        std::fprintf(stderr, "[WallTest] FAIL: test arena failed to generate.\n");
        return false;
    }
    std::printf("[WallTest] Arena: %u tris, %u BVH nodes.\n",
                world.triangleCount(), world.bvhNodeCount());

    // Test 1: Clear shot across open ground (should NOT be blocked)
    {
        const collision::Vec3f muzzle  {-15000.0f,  0.0f, 100.0f};
        const collision::Vec3f target  {-13000.0f,  0.0f, 100.0f};
        const bool valid = world.validateShotLineOfSight(muzzle, target, 10);
        std::printf("[WallTest] Open-air shot: %s\n", valid ? "PASS (clear)" : "FAIL (blocked)");
        if (!valid) return false;
    }

    // Test 2: Shot directly through a concrete apartment block (should be BLOCKED for pen=5)
    {
        // Block A occupies X=[2000,4000], Y=[3000,4500], Z=[0,2400]
        const collision::Vec3f muzzle  {1500.0f, 3750.0f, 150.0f}; // just outside Block A
        const collision::Vec3f target  {4500.0f, 3750.0f, 150.0f}; // just past Block A
        const bool blocked = !world.validateShotLineOfSight(muzzle, target, 5); // pistol pen=5 < concrete=35
        std::printf("[WallTest] Concrete wall block (pistol): %s\n",
                    blocked ? "PASS (blocked)" : "FAIL (should block)");
        if (!blocked) return false;
    }

    // Test 3: Same shot with high-pen rifle (pen=40 > concrete=35) → should PASS THROUGH
    {
        const collision::Vec3f muzzle  {1500.0f, 3750.0f, 150.0f};
        const collision::Vec3f target  {4500.0f, 3750.0f, 150.0f};
        const bool valid = world.validateShotLineOfSight(muzzle, target, 40); // high-pen
        std::printf("[WallTest] Concrete wall penetration (rifle): %s\n",
                    valid ? "PASS (penetrated)" : "FAIL (should penetrate)");
        if (!valid) return false;
    }

    // Test 4: Ground-snap on open terrain returns Z ~= 0 (slab top is 0.0f)
    {
        const collision::Vec3f above{-15000.0f, 0.0f, 1000.0f};
        const float snappedZ = world.snapToSurface(above);
        const bool ok = (snappedZ >= -1.0f && snappedZ <= 1.0f);
        std::printf("[WallTest] Ground-snap terrain (Z=%.2f): %s\n",
                    static_cast<double>(snappedZ), ok ? "PASS" : "FAIL");
        if (!ok) return false;
    }

    // Test 5: Floor-snap inside Block A second floor (~1600cm slab top)
    {
        // Above the second floor plate at z=1600-1620cm → snap to 1620.0f
        const collision::Vec3f above{3000.0f, 3750.0f, 2000.0f};
        const float snappedZ = world.snapToSurface(above);
        const bool ok = (snappedZ >= 1600.0f && snappedZ <= 1640.0f);
        std::printf("[WallTest] Floor-snap apartment 2F (Z=%.2f): %s\n",
                    static_cast<double>(snappedZ), ok ? "PASS" : "FAIL");
        if (!ok) return false;
    }

    std::printf("[WallTest] All 5 tests PASSED.\n");
    return true;
}

} // namespace

int main(int argc, char** argv) {
    const char* hostIp  = "127.0.0.1";
    uint16_t    port    = 7777;
    std::size_t numBots = 50;
    int         runSec  = 10;
    bool        wallTestOnly = false;

    for (int i = 1; i < argc; ++i) {
        if (std::strcmp(argv[i], "--host") == 0 && i + 1 < argc)        hostIp  = argv[++i];
        else if (std::strcmp(argv[i], "--port") == 0 && i + 1 < argc)   port    = static_cast<uint16_t>(std::atoi(argv[++i]));
        else if (std::strcmp(argv[i], "--bots") == 0 && i + 1 < argc)   numBots = static_cast<std::size_t>(std::atoi(argv[++i]));
        else if (std::strcmp(argv[i], "--duration") == 0 && i + 1 < argc) runSec = std::atoi(argv[++i]);
        else if (std::strcmp(argv[i], "--wall-test") == 0)              wallTestOnly = true;
    }

    // Always run offline wall-occlusion unit tests first
    if (!runWallOcclusionTest()) {
        std::fprintf(stderr, "[TestBot] Wall-occlusion unit tests FAILED.\n");
        return 1;
    }

    if (wallTestOnly) {
        return 0;
    }

    if (enet_initialize() != 0) {
        std::fprintf(stderr, "[TestBot] Failed to initialize ENet.\n");
        return 1;
    }

    ENetAddress serverAddr{};
    enet_address_set_host(&serverAddr, hostIp);
    serverAddr.port = port;

    std::vector<BotClient> bots(numBots);
    for (std::size_t i = 0; i < numBots; ++i) {
        bots[i].id   = static_cast<uint16_t>(i);
        bots[i].pos  = {static_cast<float>(i * 250), static_cast<float>((i % 10) * 250), 0.0f};
        bots[i].host = enet_host_create(nullptr, 1, kChannelCount, 0, 0);
        if (bots[i].host == nullptr) {
            std::fprintf(stderr, "[TestBot] Failed to create ENet host for bot %zu.\n", i);
            return 1;
        }
        bots[i].peer = enet_host_connect(bots[i].host, &serverAddr, kChannelCount, 0);
        if (bots[i].peer == nullptr) {
            std::fprintf(stderr, "[TestBot] Failed to initiate connect for bot %zu.\n", i);
            return 1;
        }
    }

    std::printf("[TestBot] Spawning %zu bots -> %s:%u for %ds...\n", numBots, hostIp, port, runSec);

    std::array<std::byte, kMaxPacketBytes> txBuf{};
    uint64_t rxPackets = 0;
    uint64_t txInputs  = 0;

    const auto endTime = std::chrono::steady_clock::now() + std::chrono::seconds(runSec);
    auto nextStep      = std::chrono::steady_clock::now();

    while (std::chrono::steady_clock::now() < endTime) {
        for (auto& bot : bots) {
            ENetEvent ev{};
            while (enet_host_service(bot.host, &ev, 0) > 0) {
                if (ev.type == ENET_EVENT_TYPE_CONNECT) {
                    bot.connected = true;
                    sendHandshake(bot, txBuf);
                } else if (ev.type == ENET_EVENT_TYPE_RECEIVE) {
                    ++rxPackets;
                    const std::span<const std::byte> datagram(
                        reinterpret_cast<const std::byte*>(ev.packet->data),
                        ev.packet->dataLength
                    );
                    if (const auto hdr = parseHeader(datagram)) {
                        if (hdr->type == PacketType::S2C_HandshakeAck) {
                            if (const auto ack = parsePayload<S2C_HandshakeAckPacket>(datagram, *hdr)) {
                                if (ack->status == HandshakeStatus::Accepted) {
                                    bot.authenticated = true;
                                    bot.assignedId    = ack->assignedPlayerId;
                                }
                            }
                        }
                    }
                    enet_packet_destroy(ev.packet);
                } else if (ev.type == ENET_EVENT_TYPE_DISCONNECT) {
                    bot.connected = bot.authenticated = false;
                }
            }

            if (bot.authenticated) {
                bot.yawDeg = std::fmod(bot.yawDeg + 4.5f, 360.0f);
                const float rad   = bot.yawDeg * 0.0174532925f;
                const float speed = 600.0f;
                const float dt    = 1.0f / 30.0f;
                bot.pos.x += std::cos(rad) * speed * dt;
                bot.pos.y += std::sin(rad) * speed * dt;

                const C2S_PlayerInputPacket input{
                    .inputSequence    = ++bot.inputSeq,
                    .clientTick       = bot.inputSeq,
                    .position         = {bot.pos.x, bot.pos.y, bot.pos.z},
                    .velocity         = quantizeVelocity(std::cos(rad)*speed, std::sin(rad)*speed, 0.0f),
                    .yawQuantized     = quantizeYaw(bot.yawDeg),
                    .pitchQuantized   = quantizePitch(0.0f),
                    .stanceFlags      = static_cast<uint16_t>(FLAG_GROUNDED | FLAG_SPRINTING),
                    .currentStamina   = 80,
                    .slidePhase       = 0,
                    .equippedWeaponId = 101,
                };

                const std::size_t bytes = serializePacket(
                    txBuf, PacketType::C2S_PlayerInput, NetworkChannel::Movement, ++bot.txSeq, currentUtcMs(), input
                );
                if (bytes > 0) {
                    ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, 0);
                    if (pkt != nullptr) {
                        enet_peer_send(bot.peer, static_cast<enet_uint8>(NetworkChannel::Movement), pkt);
                        ++txInputs;
                    }
                }
            }
        }

        nextStep += std::chrono::milliseconds(33);
        std::this_thread::sleep_until(nextStep);
    }

    std::size_t authedCount = 0;
    for (auto& bot : bots) {
        if (bot.authenticated) ++authedCount;
        if (bot.peer  != nullptr) enet_peer_disconnect_now(bot.peer, 0);
        if (bot.host  != nullptr) enet_host_destroy(bot.host);
    }
    enet_deinitialize();

    std::printf("[TestBot] Done. Authenticated=%zu/%zu | TX Inputs=%llu | RX Broadcasts=%llu\n",
                authedCount, numBots,
                static_cast<unsigned long long>(txInputs),
                static_cast<unsigned long long>(rxPackets));
    return (authedCount == numBots) ? 0 : 1;
}
