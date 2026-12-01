#include "TestHarness.hpp"
#include "LootManager.hpp"
#include "ServerCore.hpp"

#include <memory>

using namespace chornobyl::server;
using namespace chornobyl::net;

int main() {
    // -----------------------------------------------------------------------
    // Task 10: Emission Zone Shrinking & Lifecycle Progression
    // -----------------------------------------------------------------------
    {
        EmissionZoneManager ez;
        ez.reset();
        CH_EXPECT_EQ(static_cast<uint8_t>(ez.state), static_cast<uint8_t>(EmissionState::Waiting));
        const float initialR = ez.currentRadius;

        // Step past waiting phase (30s) into Shrinking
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

        // Build batch 0 to discover item #1's exact world position
        S2C_LootSpawnBatchPacket batch{};
        CH_EXPECT_TRUE(loot->buildSpawnBatch(0, 0, batch));
        CH_EXPECT_TRUE(batch.itemCount > 0);

        const WorldLootItem& target = batch.items[0];
        const Vec3f playerPos{target.x, target.y, target.z};

        PlayerLoadout p1Loadout{};
        PlayerLoadout p2Loadout{};

        // Two players try to pick up the exact same lootInstanceId on the same tick
        const bool p1Won = loot->validateAndPickup(target.lootInstanceId, playerPos, true, p1Loadout);
        const bool p2Won = loot->validateAndPickup(target.lootInstanceId, playerPos, true, p2Loadout);

        CH_EXPECT_TRUE(p1Won);
        CH_EXPECT_FALSE(p2Won); // Zero item duplication!

        // Out-of-range pickup (> 350cm) must fail
        const WorldLootItem& second = batch.items[1];
        const Vec3f farPos{second.x + 1000.0f, second.y, second.z};
        CH_EXPECT_FALSE(loot->validateAndPickup(second.lootInstanceId, farPos, true, p2Loadout));

        // Dead player pickup must fail
        CH_EXPECT_FALSE(loot->validateAndPickup(second.lootInstanceId, {second.x, second.y, second.z}, false, p2Loadout));
    }

    // -----------------------------------------------------------------------
    // Task 9: ServerCore Initialization & Fixed-Timestep Sanity
    // -----------------------------------------------------------------------
    {
        ServerConfig cfg{};
        cfg.port = 17998;
        auto server = std::make_unique<ServerCore>(cfg);
        CH_EXPECT_TRUE(server->initialize());
        for (int i = 0; i < 60; ++i) {
            server->tick(1.0f / 60.0f);
        }
        CH_EXPECT_EQ(server->tickCounter(), 60U);
        server->shutdown();
    }

    CH_TEST_SUMMARY("TestServerSystems");
}
