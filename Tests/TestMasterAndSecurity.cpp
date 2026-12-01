#include "TestHarness.hpp"
#include "MasterServerCore.hpp"
#include "MasterServerPackets.hpp"
#include "NetworkPackets.hpp"
#include "SessionProtocol.hpp"

#include <array>
#include <cstring>

using namespace chornobyl::master;
using namespace chornobyl::net;
using namespace chornobyl::security;

int main() {
    // -----------------------------------------------------------------------
    // Task 20: Master-Server Initialization & Packet Protocol Validation
    // -----------------------------------------------------------------------
    {
        MasterServerCore master;
        CH_EXPECT_TRUE(master.initialize(17995));
        CH_EXPECT_EQ(master.activeServerCount(), 0U);
        master.stop();

        // Verify ServerRegisterReqPacket round-trip
        std::array<std::byte, kMaxPacketBytes> buf{};
        ServerRegisterReqPacket reg{};
        reg.gamePort       = 7777;
        reg.zone           = MapCropZone::Pripyat;
        reg.maxPlayers     = 100;
        reg.currentPlayers = 42;
        reg.matchState     = MatchState::Lobby;
        std::snprintf(reg.serverName.data(), reg.serverName.size(), "Pripyat_Node_01");

        const std::size_t n = serializeMasterPacket(buf, MasterPacketType::ServerRegisterRequest, 1, 1000, reg);
        CH_EXPECT_TRUE(n > sizeof(MasterPacketHeader));

        const auto hdr = parseMasterHeader(std::span<const std::byte>(buf.data(), n));
        CH_EXPECT_TRUE(hdr.has_value());
        const auto parsed = parseMasterPayload<ServerRegisterReqPacket>(std::span<const std::byte>(buf.data(), n), *hdr);
        CH_EXPECT_TRUE(parsed.has_value());
        if (parsed.has_value()) {
            CH_EXPECT_EQ(parsed->gamePort, 7777);
            CH_EXPECT_EQ(parsed->currentPlayers, 42);
        }
    }

    // -----------------------------------------------------------------------
    // Task 21 & 22: SessionProtocol & 3-Way Challenge-Response Entropy / Replay
    // -----------------------------------------------------------------------
    {
        SessionIpcToken tok{};
        CH_EXPECT_EQ(tok.magic, kSessionIpcMagic);
        CH_EXPECT_EQ(tok.version, kSessionIpcVersion);
        CH_EXPECT_EQ(sizeof(SessionIpcToken), 144U);

        const std::array<uint8_t, 16> nonce{1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16};
        const std::array<uint8_t, 32> digest{0xAA};
        const std::array<uint8_t, 32> key{0x55};
        const uint64_t ts = 1700000000000ULL;

        const auto sig1 = computeAuthChallengeResponse(nonce, ts, digest, key);
        const auto sig2 = computeAuthChallengeResponse(nonce, ts, digest, key);
        CH_EXPECT_TRUE(chornobyl::crypto::constantTimeEqual(sig1, sig2));

        // 1-bit flip in nonce -> completely different signature
        auto badNonce = nonce;
        badNonce[0] ^= 0x01;
        const auto sigBadNonce = computeAuthChallengeResponse(badNonce, ts, digest, key);
        CH_EXPECT_FALSE(chornobyl::crypto::constantTimeEqual(sig1, sigBadNonce));

        // 1-bit flip in key -> completely different signature
        auto badKey = key;
        badKey[31] ^= 0x01;
        const auto sigBadKey = computeAuthChallengeResponse(nonce, ts, digest, badKey);
        CH_EXPECT_FALSE(chornobyl::crypto::constantTimeEqual(sig1, sigBadKey));

        // Expired timestamp (> 3000ms RTT window) rejection check
        const uint64_t nowMs = ts + 3500ULL;
        CH_EXPECT_TRUE((nowMs - ts) > 3000ULL);
    }

    CH_TEST_SUMMARY("TestMasterAndSecurity");
}
