#include "TestHarness.hpp"
#include "LockFreeRingBuffer.hpp"
#include "SnapshotInterpolator.hpp"

#include <cstdint>
#include <thread>

using namespace chornobyl::client;
using namespace chornobyl::net;

int main() {
    // -----------------------------------------------------------------------
    // Task 13: 10,000,000-op SPSC LockFreeRingBuffer Memory-Ordering Stress Test
    // -----------------------------------------------------------------------
    {
        LockFreeRingBuffer<uint64_t, 1024> ring;
        constexpr uint64_t kTotalItems = 10'000'000ULL;
        bool consumerError = false;

        std::thread producer([&]() {
            for (uint64_t i = 1; i <= kTotalItems; ++i) {
                while (!ring.push(i)) {
                    std::this_thread::yield();
                }
            }
        });

        std::thread consumer([&]() {
            uint64_t expected = 1;
            uint64_t val      = 0;
            while (expected <= kTotalItems) {
                if (ring.pop(val)) {
                    if (val != expected) {
                        consumerError = true;
                        break;
                    }
                    ++expected;
                } else {
                    std::this_thread::yield();
                }
            }
        });

        producer.join();
        consumer.join();

        CH_EXPECT_FALSE(consumerError);
        CH_EXPECT_TRUE(ring.empty());
        std::printf("[TestClientConcurrency] SPSC 10M push/pop stress test: %s\n",
                    !consumerError ? "PASS" : "FAIL");
    }

    // -----------------------------------------------------------------------
    // Task 14: SnapshotInterpolator Jitter, Packet Loss & Shortest-Arc Yaw
    // -----------------------------------------------------------------------
    {
        SnapshotInterpolator interp;

        S2C_PlayerStatePacket s1{};
        s1.playerId     = 1;
        s1.position     = {0.0f, 0.0f, 0.0f};
        s1.yawQuantized = quantizeYaw(350.0f);
        s1.stanceFlags  = FLAG_SPRINTING;
        interp.pushSnapshot(1000, s1);

        // Simulate 150ms burst packet loss before next snapshot arrives at t=1150
        S2C_PlayerStatePacket s2{};
        s2.playerId     = 1;
        s2.position     = {150.0f, 300.0f, 0.0f};
        s2.yawQuantized = quantizeYaw(10.0f); // Shortest arc from 350 -> 10 is +20 deg via 0!
        s2.stanceFlags  = FLAG_SLIDING;
        interp.pushSnapshot(1150, s2);

        // Render at t=1125ms -> target = 1125 - 50 = 1075ms (midpoint between 1000 and 1150)
        InterpolatedPose pose{};
        CH_EXPECT_TRUE(interp.sampleInterpolated(1125, pose));
        CH_EXPECT_NEAR(pose.position.x, 75.0f, 0.5);
        CH_EXPECT_NEAR(pose.position.y, 150.0f, 0.5);

        // Shortest arc midpoint between 350 and 10 is 360 (0 deg), NOT 180 deg!
        float normYaw = std::fmod(pose.yawDeg, 360.0f);
        if (normYaw < 0.0f) normYaw += 360.0f;
        CH_EXPECT_TRUE(normYaw < 1.0f || normYaw > 359.0f);

        // Discrete stance flags must never be bitwise-blended
        CH_EXPECT_TRUE(pose.stanceFlags == FLAG_SPRINTING || pose.stanceFlags == FLAG_SLIDING);
    }

    CH_TEST_SUMMARY("TestClientConcurrency");
}
