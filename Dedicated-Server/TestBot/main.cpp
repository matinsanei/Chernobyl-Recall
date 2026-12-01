#include "LagCompensator.hpp"
#include "MasterServerPackets.hpp"
#include "NetworkPackets.hpp"
#include "ServerCore.hpp"
#include "SpatialWorld.hpp"
#include "WorldCollision.hpp"

#include <enet/enet.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <thread>
#include <vector>

namespace {

namespace net       = chornobyl::net;
namespace server    = chornobyl::server;
namespace collision = chornobyl::collision;
namespace master    = chornobyl::master;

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
    std::array<uint8_t, 32> moduleDigest{};
};

[[nodiscard]] std::array<uint8_t, 32> testSessionAuthKey() noexcept {
    std::array<uint8_t, 32> key{};
    if (const char* envKey = std::getenv("CHORNOBYL_SERVER_KEY")) {
        const std::size_t len = (std::strlen(envKey) < key.size()) ? std::strlen(envKey) : key.size();
        std::memcpy(key.data(), envKey, len);
    } else {
        constexpr const char kDevKey[] = "Chornobyl_Local_Dev_Loopback_Key";
        std::memcpy(key.data(), kDevKey, sizeof(kDevKey) - 1);
    }
    return key;
}

[[nodiscard]] uint64_t currentUtcMs() noexcept {
    const auto now = std::chrono::system_clock::now().time_since_epoch();
    return static_cast<uint64_t>(std::chrono::duration_cast<std::chrono::milliseconds>(now).count());
}

void sendHello(BotClient& bot, std::array<std::byte, kMaxPacketBytes>& txBuf) noexcept {
    const uint64_t nowMs = currentUtcMs();

    C2S_HelloPacket hello{};
    hello.protocolVersion       = kProtocolVersion;
    hello.protocolBuildHash     = kProtocolBuildHash;
    hello.clientBuildId         = 1;
    hello.launchTimestampMs     = nowMs;
    hello.moduleIntegrityDigest = bot.moduleDigest;
    std::snprintf(hello.playerCallsign.data(), hello.playerCallsign.size(), "Bot_%03u", bot.id);

    const std::size_t bytes = serializePacket(
        txBuf, PacketType::C2S_Hello, NetworkChannel::Control, ++bot.txSeq, nowMs, hello
    );
    if (bytes > 0) {
        ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, ENET_PACKET_FLAG_RELIABLE);
        if (pkt != nullptr) {
            enet_peer_send(bot.peer, static_cast<enet_uint8>(NetworkChannel::Control), pkt);
        }
    }
}

void sendAuthResponse(
    BotClient& bot,
    const S2C_AuthChallengePacket& challenge,
    std::array<std::byte, kMaxPacketBytes>& txBuf) noexcept
{
    const uint64_t nowMs = currentUtcMs();
    const auto authKey = testSessionAuthKey();

    C2S_AuthResponsePacket resp{};
    resp.challengeNonce    = challenge.challengeNonce;
    resp.clientTimestampMs = nowMs;
    resp.responseSignature = computeAuthChallengeResponse(
        challenge.challengeNonce,
        challenge.serverTimestampMs,
        bot.moduleDigest,
        authKey
    );

    const std::size_t bytes = serializePacket(
        txBuf, PacketType::C2S_AuthResponse, NetworkChannel::Control, ++bot.txSeq, nowMs, resp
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
    auto worldPtr = std::make_unique<SpatialWorld>();
    SpatialWorld& world = *worldPtr;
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

[[nodiscard]] bool queryMasterServer(
    const char* masterHost,
    char* outServerIp,
    std::size_t outIpSize,
    uint16_t& outServerPort) noexcept
{
    char ip[64]{"127.0.0.1"};
    uint16_t port = master::kDefaultMasterPort;

    const char* colon = std::strchr(masterHost, ':');
    if (colon != nullptr) {
        const std::size_t ipLen = static_cast<std::size_t>(colon - masterHost);
        if (ipLen < sizeof(ip)) {
            std::memcpy(ip, masterHost, ipLen);
            ip[ipLen] = '\0';
        }
        port = static_cast<uint16_t>(std::atoi(colon + 1));
    } else if (masterHost[0] != '\0') {
        std::snprintf(ip, sizeof(ip), "%s", masterHost);
    }

    ENetAddress masterAddr{};
    enet_address_set_host(&masterAddr, ip);
    masterAddr.port = port;

    ENetHost* clientHost = enet_host_create(nullptr, 1, 2, 0, 0);
    if (clientHost == nullptr) {
        std::fprintf(stderr, "[TestBot] Failed to create ENet host for matchmaker query.\n");
        return false;
    }

    ENetPeer* peer = enet_host_connect(clientHost, &masterAddr, 2, 0);
    if (peer == nullptr) {
        std::fprintf(stderr, "[TestBot] Failed to connect to Master Server at %s:%u\n", ip, port);
        enet_host_destroy(clientHost);
        return false;
    }

    std::printf("[TestBot] Querying Master Server at %s:%u for active lobby...\n", ip, port);

    ENetEvent ev{};
    bool connected = false;
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(3);
    while (std::chrono::steady_clock::now() < deadline) {
        if (enet_host_service(clientHost, &ev, 50) > 0) {
            if (ev.type == ENET_EVENT_TYPE_CONNECT) {
                connected = true;
                break;
            }
        }
    }

    if (!connected) {
        std::fprintf(stderr, "[TestBot] Master Server connection timed out.\n");
        enet_peer_reset(peer);
        enet_host_destroy(clientHost);
        return false;
    }

    const uint64_t nowMs = currentUtcMs();
    const uint64_t nonce = 0x999911ULL;
    master::ClientMatchmakeReqPacket req{};
    req.protocolBuildHash  = kProtocolBuildHash;
    req.clientBuildId      = 1;
    req.timestampUtcMs     = nowMs;
    req.sessionNonce       = nonce;
    req.dynamicSessionHash = computeDynamicSessionHash(
        nowMs, nonce, req.clientBuildId, std::array<uint8_t, 32>{}, testSessionAuthKey()
    );
    req.preferredZone      = master::MapCropZone::Pripyat;
    std::snprintf(req.playerCallsign.data(), req.playerCallsign.size(), "TestBot_Query");

    std::array<std::byte, kMaxPacketBytes> txBuf{};
    const std::size_t bytes = master::serializeMasterPacket(
        txBuf, master::MasterPacketType::ClientMatchmakeRequest, 1, nowMs, req
    );
    if (bytes > 0) {
        ENetPacket* pkt = enet_packet_create(txBuf.data(), bytes, ENET_PACKET_FLAG_RELIABLE);
        if (pkt != nullptr) {
            enet_peer_send(peer, 1, pkt);
        }
    }

    bool received = false;
    const auto respDeadline = std::chrono::steady_clock::now() + std::chrono::seconds(3);
    while (std::chrono::steady_clock::now() < respDeadline) {
        if (enet_host_service(clientHost, &ev, 50) > 0) {
            if (ev.type == ENET_EVENT_TYPE_RECEIVE) {
                const std::span<const std::byte> datagram(
                    reinterpret_cast<const std::byte*>(ev.packet->data),
                    ev.packet->dataLength
                );
                const auto hdr = master::parseMasterHeader(datagram);
                if (hdr.has_value() && hdr->type == master::MasterPacketType::ClientMatchmakeResponse) {
                    const auto resp = master::parseMasterPayload<master::ClientMatchmakeRespPacket>(datagram, *hdr);
                    if (resp.has_value()) {
                        if (resp->status == master::MatchmakeStatus::Success) {
                            std::snprintf(outServerIp, outIpSize, "%s", resp->serverIp.data());
                            outServerPort = resp->serverPort;
                            std::printf("[TestBot] Matchmaker routed to GameServer %s:%u (Ticket #%llu, Lobby: %u)\n",
                                        outServerIp, outServerPort,
                                        static_cast<unsigned long long>(resp->matchTicket),
                                        resp->currentLobbyPlayers);
                            received = true;
                        } else {
                            std::fprintf(stderr, "[TestBot] Matchmaker returned status: %u\n", static_cast<unsigned>(resp->status));
                        }
                    }
                }
                enet_packet_destroy(ev.packet);
                if (received) break;
            }
        }
    }

    enet_peer_disconnect_now(peer, 0);
    enet_host_destroy(clientHost);
    return received;
}

[[nodiscard]] bool runLagCompensatorTest() noexcept {
    LagCompensator lagComp;

    // Simulate a sliding target moving from X=1000 to X=1500 between t=1000ms and t=1200ms
    std::array<PlayerHitboxSnapshot, kMaxLobbyPlayers> snap1{};
    snap1[1] = PlayerHitboxSnapshot{ .active = true, .position = {1000.0f, 0.0f, 0.0f}, .stanceFlags = FLAG_SLIDING };
    lagComp.recordSnapshot(1000, snap1);

    std::array<PlayerHitboxSnapshot, kMaxLobbyPlayers> snap2{};
    snap2[1] = PlayerHitboxSnapshot{ .active = true, .position = {1500.0f, 0.0f, 0.0f}, .stanceFlags = FLAG_SLIDING };
    lagComp.recordSnapshot(1200, snap2);

    // 1. Simulated 100ms latency shot (serverNow=1200ms, clientRenderTimestampMs=1100ms) -> target rewound to X=1250
    net::Vec3f rewoundPos{};
    float capsuleHeight = 0.0f;
    if (!lagComp.getRewoundPlayerPose(1, 1200, 1100, rewoundPos, capsuleHeight)) {
        std::fprintf(stderr, "[LagTest] FAIL: getRewoundPlayerPose returned false.\n");
        return false;
    }

    const bool interpOk = (std::abs(rewoundPos.x - 1250.0f) < 1.0f) &&
                          (std::abs(capsuleHeight - kSlidingCapsuleHeightCm) < 1.0f);
    std::printf("[LagTest] 100ms rewind interpolation (X=%.1f, H=%.1f): %s\n",
                static_cast<double>(rewoundPos.x), static_cast<double>(capsuleHeight),
                interpOk ? "PASS" : "FAIL");
    if (!interpOk) return false;

    // 2. Ray at sliding chest height (Z=50cm) aimed at rewound X=1250 -> HIT
    float hitDist = 0.0f;
    const bool hitSliding = LagCompensator::rayIntersectsCapsule(
        {1250.0f, -500.0f, 50.0f}, {0.0f, 1.0f, 0.0f},
        rewoundPos, capsuleHeight, kPlayerCapsuleRadiusCm, hitDist
    );
    std::printf("[LagTest] 100ms-latency shot vs sliding target (Z=50cm): %s\n",
                hitSliding ? "PASS (hit)" : "FAIL (miss)");
    if (!hitSliding) return false;

    // 3. Ray at standing head height (Z=160cm) while target is sliding (H=85cm) -> MISS
    const bool missOverHead = !LagCompensator::rayIntersectsCapsule(
        {1250.0f, -500.0f, 160.0f}, {0.0f, 1.0f, 0.0f},
        rewoundPos, capsuleHeight, kPlayerCapsuleRadiusCm, hitDist
    );
    std::printf("[LagTest] High shot over sliding hitbox (Z=160cm): %s\n",
                missOverHead ? "PASS (missed)" : "FAIL (false hit)");
    if (!missOverHead) return false;

    // 4. Max 250ms rewind clamp test (clientRenderTimestampMs=800ms at serverNow=1200ms -> clamped to 950ms -> X=1000)
    net::Vec3f clampedPos{};
    float clampedH = 0.0f;
    if (!lagComp.getRewoundPlayerPose(1, 1200, 800, clampedPos, clampedH)) {
        return false;
    }
    const bool clampOk = (std::abs(clampedPos.x - 1000.0f) < 1.0f);
    std::printf("[LagTest] Max 250ms rewind anti-lag-switch clamp: %s\n",
                clampOk ? "PASS" : "FAIL");
    if (!clampOk) return false;

    std::printf("[LagTest] All 4 lag compensation tests PASSED.\n");
    return true;
}

[[nodiscard]] bool runBVHBenchmark() noexcept {
    auto worldPtr = std::make_unique<SpatialWorld>();
    SpatialWorld& world = *worldPtr;
    world.generatePripyatBenchmarkMesh(20000);

    if (!world.isLoaded() || world.triangleCount() < 20000) {
        std::fprintf(stderr, "[BVHBench] FAIL: Pripyat mesh has %u tris (< 20000).\n", world.triangleCount());
        return false;
    }

    constexpr uint32_t kNumRays = 10000;
    uint32_t hitCount = 0;

    const auto start = std::chrono::steady_clock::now();
    for (uint32_t i = 0; i < kNumRays; ++i) {
        const float angle = static_cast<float>(i) * 0.0174532925f;
        const float ox = -20000.0f + static_cast<float>((i % 200) * 200);
        const float oy = -20000.0f + static_cast<float>(((i / 200) % 50) * 800);
        const collision::Vec3f origin{ox, oy, 200.0f};
        const collision::Vec3f dir{std::cos(angle), std::sin(angle), -0.02f};
        if (const auto hit = world.raycastWorld(origin, dir, 50000.0f)) {
            if (hit->hit != 0) {
                ++hitCount;
            }
        }
    }
    const auto end = std::chrono::steady_clock::now();
    const double totalMs = std::chrono::duration<double, std::milli>(end - start).count();
    const double usPerRay = (totalMs * 1000.0) / static_cast<double>(kNumRays);

    const bool ok = (totalMs < 50.0) && (hitCount > 0);
    std::printf("[BVHBench] %u tris, %u BVH nodes | %u rays in %.2f ms (%.2f us/ray, hits=%u): %s\n",
                world.triangleCount(), world.bvhNodeCount(), kNumRays,
                totalMs, usPerRay, hitCount, ok ? "PASS" : "FAIL");
    return ok;
}

[[nodiscard]] bool runServerTickBenchmark(uint32_t benchmarkTicks, std::size_t numBots) noexcept {
    if (enet_initialize() != 0) {
        std::fprintf(stderr, "[TickBench] Failed to initialize ENet.\n");
        return false;
    }

    ServerConfig cfg{};
    cfg.port       = 17990;
    cfg.tickRateHz = 60;
    auto server = std::make_unique<ServerCore>(cfg);
    if (!server->initialize()) {
        std::fprintf(stderr, "[TickBench] Failed to initialize in-process ServerCore.\n");
        enet_deinitialize();
        return false;
    }

    ENetAddress serverAddr{};
    enet_address_set_host(&serverAddr, "127.0.0.1");
    serverAddr.port = cfg.port;

    const std::size_t activeBotCount = std::min<std::size_t>(numBots, kMaxLobbyPlayers);
    std::vector<BotClient> bots(activeBotCount);
    for (std::size_t i = 0; i < activeBotCount; ++i) {
        bots[i].id   = static_cast<uint16_t>(i);
        bots[i].pos  = {static_cast<float>((i % 10) * 400), static_cast<float>((i / 10) * 400), 0.0f};
        bots[i].host = enet_host_create(nullptr, 1, kChannelCount, 0, 0);
        if (bots[i].host == nullptr) {
            server->shutdown();
            enet_deinitialize();
            return false;
        }
        bots[i].peer = enet_host_connect(bots[i].host, &serverAddr, kChannelCount, 0);
        if (bots[i].peer == nullptr) {
            server->shutdown();
            enet_deinitialize();
            return false;
        }
    }

    std::array<std::byte, kMaxPacketBytes> txBuf{};
    auto pumpBotsOnce = [&](bool sendGameplayLoad, uint32_t tickIdx) noexcept {
        for (auto& bot : bots) {
            ENetEvent ev{};
            while (enet_host_service(bot.host, &ev, 0) > 0) {
                if (ev.type == ENET_EVENT_TYPE_CONNECT) {
                    bot.connected = true;
                    sendHello(bot, txBuf);
                } else if (ev.type == ENET_EVENT_TYPE_RECEIVE) {
                    const std::span<const std::byte> datagram(
                        reinterpret_cast<const std::byte*>(ev.packet->data),
                        ev.packet->dataLength
                    );
                    if (const auto hdr = parseHeader(datagram)) {
                        if (hdr->type == PacketType::S2C_AuthChallenge) {
                            if (const auto ch = parsePayload<S2C_AuthChallengePacket>(datagram, *hdr)) {
                                sendAuthResponse(bot, *ch, txBuf);
                            }
                        } else if (hdr->type == PacketType::S2C_HandshakeAck) {
                            if (const auto ack = parsePayload<S2C_HandshakeAckPacket>(datagram, *hdr)) {
                                if (ack->status == HandshakeStatus::Accepted) {
                                    bot.authenticated = true;
                                    bot.assignedId    = ack->assignedPlayerId;
                                }
                            }
                        }
                    }
                    enet_packet_destroy(ev.packet);
                }
            }

            if (sendGameplayLoad && bot.authenticated) {
                bot.yawDeg = std::fmod(bot.yawDeg + 4.5f, 360.0f);
                const float rad   = bot.yawDeg * 0.0174532925f;
                const float speed = 600.0f;
                const float dt    = 1.0f / 60.0f;
                bot.pos.x += std::cos(rad) * speed * dt;
                bot.pos.y += std::sin(rad) * speed * dt;

                const C2S_PlayerInputPacket input{
                    .inputSequence    = ++bot.inputSeq,
                    .clientTick       = bot.inputSeq,
                    .position         = {bot.pos.x, bot.pos.y, bot.pos.z},
                    .velocity         = quantizeVelocity(std::cos(rad) * speed, std::sin(rad) * speed, 0.0f),
                    .yawQuantized     = quantizeYaw(bot.yawDeg),
                    .pitchQuantized   = quantizePitch(0.0f),
                    .stanceFlags      = static_cast<uint16_t>(FLAG_GROUNDED | FLAG_SPRINTING),
                    .currentStamina   = 80,
                    .slidePhase       = 0,
                    .equippedWeaponId = 101,
                };
                const std::size_t inBytes = serializePacket(
                    txBuf, PacketType::C2S_PlayerInput, NetworkChannel::Movement, ++bot.txSeq, currentUtcMs(), input
                );
                if (inBytes > 0) {
                    if (ENetPacket* pkt = enet_packet_create(txBuf.data(), inBytes, 0)) {
                        enet_peer_send(bot.peer, static_cast<enet_uint8>(NetworkChannel::Movement), pkt);
                    }
                }

                // Every 6th tick per bot (~10 shots/sec per bot -> ~1,000 BVH/LagComp raycasts/sec), fire weapon
                if ((tickIdx + bot.id) % 6 == 0) {
                    const uint64_t nowMs = currentUtcMs();
                    const C2S_WeaponFirePacket fire{
                        .shotSequence            = bot.inputSeq,
                        .clientTick              = bot.inputSeq,
                        .weaponId                = 101,
                        .fireMode                = 0,
                        .ammoRemaining           = 29,
                        .muzzleOrigin            = {bot.pos.x, bot.pos.y, bot.pos.z + 140.0f},
                        .aimDirection            = {std::cos(rad), std::sin(rad), 0.0f},
                        .clientRenderTimestampMs = (nowMs > 80) ? (nowMs - 80) : nowMs,
                    };
                    const std::size_t fireBytes = serializePacket(
                        txBuf, PacketType::C2S_WeaponFire, NetworkChannel::Gameplay, ++bot.txSeq, nowMs, fire
                    );
                    if (fireBytes > 0) {
                        if (ENetPacket* pkt = enet_packet_create(txBuf.data(), fireBytes, ENET_PACKET_FLAG_RELIABLE)) {
                            enet_peer_send(bot.peer, static_cast<enet_uint8>(NetworkChannel::Gameplay), pkt);
                        }
                    }
                }
            }
        }
    };

    // Warmup: complete 3-way handshake for all bots
    for (uint32_t w = 0; w < 60; ++w) {
        pumpBotsOnce(false, 0);
        server->tick(1.0f / 60.0f);
        std::this_thread::sleep_for(std::chrono::milliseconds(2));
    }

    std::size_t authedBots = 0;
    for (const auto& b : bots) {
        if (b.authenticated) ++authedBots;
    }

    std::vector<double> tickTimesMs;
    tickTimesMs.reserve(benchmarkTicks);

    for (uint32_t t = 0; t < benchmarkTicks; ++t) {
        pumpBotsOnce(true, t);

        const auto t0 = std::chrono::steady_clock::now();
        server->tick(1.0f / 60.0f);
        const auto t1 = std::chrono::steady_clock::now();
        tickTimesMs.push_back(std::chrono::duration<double, std::milli>(t1 - t0).count());
    }

    std::sort(tickTimesMs.begin(), tickTimesMs.end());
    const double p50 = tickTimesMs[(tickTimesMs.size() * 50) / 100];
    const double p95 = tickTimesMs[(tickTimesMs.size() * 95) / 100];
    const double p99 = tickTimesMs[(tickTimesMs.size() * 99) / 100];

    const bool ok = (authedBots == activeBotCount) && (p99 < 16.6);
    std::printf("[TickBench] %u ticks (%zu/%zu active bots, 60Hz combat+movement) | p50=%.4fms | p95=%.4fms | p99=%.4fms (budget < 16.6ms): %s\n",
                benchmarkTicks, authedBots, activeBotCount, p50, p95, p99, ok ? "PASS" : "FAIL");

    for (auto& bot : bots) {
        if (bot.peer != nullptr) enet_peer_disconnect_now(bot.peer, 0);
        if (bot.host != nullptr) enet_host_destroy(bot.host);
    }
    server->shutdown();
    enet_deinitialize();
    return ok;
}

} // namespace

int main(int argc, char** argv) {
    const char* hostIp  = "127.0.0.1";
    char        discoveredIp[64]{};
    const char* masterHost = nullptr;
    uint16_t    port    = 7777;
    std::size_t numBots        = 50;
    int         runSec         = 10;
    bool        wallTestOnly   = false;
    uint32_t    benchmarkTicks = 0;

    for (int i = 1; i < argc; ++i) {
        if (std::strcmp(argv[i], "--host") == 0 && i + 1 < argc)        hostIp  = argv[++i];
        else if (std::strcmp(argv[i], "--port") == 0 && i + 1 < argc)   port    = static_cast<uint16_t>(std::atoi(argv[++i]));
        else if (std::strcmp(argv[i], "--bots") == 0 && i + 1 < argc)   numBots = static_cast<std::size_t>(std::atoi(argv[++i]));
        else if (std::strcmp(argv[i], "--duration") == 0 && i + 1 < argc) runSec = std::atoi(argv[++i]);
        else if (std::strcmp(argv[i], "--wall-test") == 0)              wallTestOnly = true;
        else if (std::strcmp(argv[i], "--master-host") == 0 && i + 1 < argc) masterHost = argv[++i];
        else if (std::strcmp(argv[i], "--benchmark-ticks") == 0 && i + 1 < argc) benchmarkTicks = static_cast<uint32_t>(std::atoi(argv[++i]));
    }

    if (benchmarkTicks > 0) {
        return runServerTickBenchmark(benchmarkTicks, numBots) ? 0 : 1;
    }

    // Always run offline wall-occlusion & lag-compensation unit tests first
    if (!runWallOcclusionTest()) {
        std::fprintf(stderr, "[TestBot] Wall-occlusion unit tests FAILED.\n");
        return 1;
    }
    if (!runLagCompensatorTest()) {
        std::fprintf(stderr, "[TestBot] Lag-compensation unit tests FAILED.\n");
        return 1;
    }
    if (!runBVHBenchmark()) {
        std::fprintf(stderr, "[TestBot] BVH 10,000-ray benchmark FAILED.\n");
        return 1;
    }

    if (wallTestOnly) {
        return 0;
    }

    if (enet_initialize() != 0) {
        std::fprintf(stderr, "[TestBot] Failed to initialize ENet.\n");
        return 1;
    }

    if (masterHost != nullptr) {
        uint16_t discoveredPort = 0;
        if (!queryMasterServer(masterHost, discoveredIp, sizeof(discoveredIp), discoveredPort)) {
            std::fprintf(stderr, "[TestBot] Matchmaker discovery failed.\n");
            enet_deinitialize();
            return 1;
        }
        hostIp = discoveredIp;
        port = discoveredPort;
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
                    sendHello(bot, txBuf);
                } else if (ev.type == ENET_EVENT_TYPE_RECEIVE) {
                    ++rxPackets;
                    const std::span<const std::byte> datagram(
                        reinterpret_cast<const std::byte*>(ev.packet->data),
                        ev.packet->dataLength
                    );
                    if (const auto hdr = parseHeader(datagram)) {
                        if (hdr->type == PacketType::S2C_AuthChallenge) {
                            if (const auto ch = parsePayload<S2C_AuthChallengePacket>(datagram, *hdr)) {
                                sendAuthResponse(bot, *ch, txBuf);
                            }
                        } else if (hdr->type == PacketType::S2C_HandshakeAck) {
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
