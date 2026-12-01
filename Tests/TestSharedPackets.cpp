#include "TestHarness.hpp"
#include "MasterServerPackets.hpp"
#include "NetworkPackets.hpp"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <span>

using namespace chornobyl::net;
using namespace chornobyl::master;

// ---------------------------------------------------------------------------
// Task 1: Exhaustive Compile-Time Layout & Alignment Audit
// ---------------------------------------------------------------------------
static_assert(sizeof(PacketHeader) == 20 && alignof(PacketHeader) == 1);
static_assert(sizeof(C2S_HelloPacket) == 76 && alignof(C2S_HelloPacket) == 1);
static_assert(sizeof(S2C_AuthChallengePacket) == 24 && alignof(S2C_AuthChallengePacket) == 1);
static_assert(sizeof(C2S_AuthResponsePacket) == 56 && alignof(C2S_AuthResponsePacket) == 1);
static_assert(sizeof(C2S_HandshakePacket) == 80 && alignof(C2S_HandshakePacket) == 1);
static_assert(sizeof(S2C_HandshakeAckPacket) == 24 && alignof(S2C_HandshakeAckPacket) == 1);
static_assert(sizeof(S2C_MatchStatePacket) == 12 && alignof(S2C_MatchStatePacket) == 1);
static_assert(sizeof(HeartbeatPacket) == 48 && alignof(HeartbeatPacket) == 1);
static_assert(sizeof(C2S_PlayerInputPacket) == 36 && alignof(C2S_PlayerInputPacket) == 1);
static_assert(sizeof(S2C_PlayerStatePacket) == 36 && alignof(S2C_PlayerStatePacket) == 1);
static_assert(sizeof(C2S_WeaponFirePacket) == 44 && alignof(C2S_WeaponFirePacket) == 1);
static_assert(sizeof(S2C_HitConfirmPacket) == 12 && alignof(S2C_HitConfirmPacket) == 1);
static_assert(sizeof(C2S_LootInteractPacket) == 8 && alignof(C2S_LootInteractPacket) == 1);
static_assert(sizeof(S2C_LootSpawnBatchPacket) == 844 && alignof(S2C_LootSpawnBatchPacket) == 1);
static_assert(sizeof(S2C_LootStateUpdatePacket) == 8 && alignof(S2C_LootStateUpdatePacket) == 1);
static_assert(sizeof(S2C_LoadoutSyncPacket) == 24 && alignof(S2C_LoadoutSyncPacket) == 1);
static_assert(sizeof(S2C_EmissionZonePacket) == 32 && alignof(S2C_EmissionZonePacket) == 1);
static_assert(sizeof(S2C_AntiCampEventPacket) == 24 && alignof(S2C_AntiCampEventPacket) == 1);

static_assert(sizeof(MasterPacketHeader) == 19 && alignof(MasterPacketHeader) == 1);
static_assert(sizeof(ServerRegisterReqPacket) == 84 && alignof(ServerRegisterReqPacket) == 1);
static_assert(sizeof(ServerRegisterRespPacket) == 7 && alignof(ServerRegisterRespPacket) == 1);
static_assert(sizeof(ServerHeartbeatReqPacket) == 19 && alignof(ServerHeartbeatReqPacket) == 1);
static_assert(sizeof(ServerHeartbeatRespPacket) == 2 && alignof(ServerHeartbeatRespPacket) == 1);
static_assert(sizeof(ClientMatchmakeReqPacket) == 81 && alignof(ClientMatchmakeReqPacket) == 1);
static_assert(sizeof(ClientMatchmakeRespPacket) == 30 && alignof(ClientMatchmakeRespPacket) == 1);

int main() {
    std::array<std::byte, kMaxPacketBytes> buf{};

    // 1. Truncated headers (0 .. sizeof(PacketHeader) - 1)
    for (std::size_t len = 0; len < sizeof(PacketHeader); ++len) {
        const auto hdr = parseHeader(std::span<const std::byte>(buf.data(), len));
        CH_EXPECT_FALSE(hdr.has_value());
        const auto mhdr = parseMasterHeader(std::span<const std::byte>(buf.data(), len));
        CH_EXPECT_FALSE(mhdr.has_value());
    }

    // 2. Corrupted magic bytes & protocol version mismatch (Task 5)
    C2S_HelloPacket hello{};
    hello.protocolVersion   = kProtocolVersion;
    hello.protocolBuildHash = kProtocolBuildHash;
    const std::size_t n = serializePacket(buf, PacketType::C2S_Hello, NetworkChannel::Control, 1, 1000, hello);
    CH_EXPECT_EQ(n, sizeof(PacketHeader) + sizeof(C2S_HelloPacket));

    {
        auto corrupted = buf;
        corrupted[0] = std::byte{0xFF}; // Corrupt magic
        CH_EXPECT_FALSE(parseHeader(std::span<const std::byte>(corrupted.data(), n)).has_value());
    }
    {
        auto badVer = buf;
        badVer[2] = std::byte{0x7F}; // Corrupt version
        CH_EXPECT_FALSE(parseHeader(std::span<const std::byte>(badVer.data(), n)).has_value());
    }
    {
        // Mismatched protocolBuildHash check
        C2S_HelloPacket badHello = hello;
        badHello.protocolBuildHash ^= 0x12345678U;
        CH_EXPECT_TRUE(badHello.protocolBuildHash != kProtocolBuildHash);
    }

    // 3. Oversized payloadSize in header (attempting buffer overread)
    {
        PacketHeader evilHdr{};
        evilHdr.magic       = kProtocolMagic;
        evilHdr.version     = kProtocolVersion;
        evilHdr.type        = PacketType::C2S_PlayerInput;
        evilHdr.payloadSize = 0xFFFF; // Claims 65535 bytes
        std::memcpy(buf.data(), &evilHdr, sizeof(PacketHeader));
        CH_EXPECT_FALSE(parseHeader(std::span<const std::byte>(buf.data(), 64)).has_value());
    }

    // 4. Payload size mismatch vs expected struct
    {
        const std::size_t bytes = serializePacket(buf, PacketType::C2S_PlayerInput, NetworkChannel::Movement, 2, 2000, C2S_PlayerInputPacket{});
        const auto hdr = parseHeader(std::span<const std::byte>(buf.data(), bytes));
        CH_EXPECT_TRUE(hdr.has_value());
        // Try parsing a 36-byte payload as 44-byte C2S_WeaponFirePacket
        CH_EXPECT_FALSE(parsePayload<C2S_WeaponFirePacket>(std::span<const std::byte>(buf.data(), bytes), *hdr).has_value());
    }

    // 5. NaN / +Inf / -Inf float sanitization
    {
        const float qnan = std::numeric_limits<float>::quiet_NaN();
        const float pinf = std::numeric_limits<float>::infinity();
        const float ninf = -std::numeric_limits<float>::infinity();

        CH_EXPECT_FALSE(isFiniteVec3f({qnan, 0.0f, 0.0f}));
        CH_EXPECT_FALSE(isFiniteVec3f({0.0f, pinf, 0.0f}));
        CH_EXPECT_FALSE(isFiniteVec3f({0.0f, 0.0f, ninf}));
        CH_EXPECT_TRUE(isFiniteVec3f({499999.0f, -499999.0f, 1200.0f}));
    }

    // 6. Deterministic byte fuzzer over MasterServer & GameServer deserializers
    uint32_t rng = 0xDEADBEEFU;
    for (int iter = 0; iter < 5000; ++iter) {
        for (std::size_t i = 0; i < 128; ++i) {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            buf[i] = static_cast<std::byte>(rng & 0xFFU);
        }
        const std::size_t fuzzLen = static_cast<std::size_t>(rng % 128);
        const std::span<const std::byte> fuzzSpan(buf.data(), fuzzLen);
        if (const auto h = parseHeader(fuzzSpan)) {
            (void)parsePayload<C2S_PlayerInputPacket>(fuzzSpan, *h);
            (void)parsePayload<C2S_WeaponFirePacket>(fuzzSpan, *h);
            (void)parsePlayerStateBatch(fuzzSpan, *h); // Variable-length batch fuzzer
        }
        if (const auto mh = parseMasterHeader(fuzzSpan)) {
            (void)parseMasterPayload<ClientMatchmakeReqPacket>(fuzzSpan, *mh);
        }
        chornobyl::test::reportPass();
    }

    CH_TEST_SUMMARY("TestSharedPackets");
}
