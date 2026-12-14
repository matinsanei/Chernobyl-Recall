#include "NetworkPackets.hpp"
#include "TestHarness.hpp"

namespace {

void testRotationAndVelocityQuantizationParity() {
    const uint16_t qYaw = chernobyl::net::quantizeYaw(180.0f);
    const float yaw = chernobyl::net::dequantizeYaw(qYaw);
    CH_EXPECT_NEAR(yaw, 180.0f, 0.1f);

    const uint16_t qPitch = chernobyl::net::quantizePitch(-45.0f);
    const float pitch = chernobyl::net::dequantizePitch(qPitch);
    CH_EXPECT_NEAR(pitch, -45.0f, 0.1f);

    const auto vel = chernobyl::net::quantizeVelocity(1450.0f, -600.0f, 0.0f);
    CH_EXPECT_EQ(vel.vx, static_cast<int16_t>(1450));
    CH_EXPECT_EQ(vel.vy, static_cast<int16_t>(-600));
    CH_EXPECT_EQ(vel.vz, static_cast<int16_t>(0));
}

} // namespace

int main() {
    testRotationAndVelocityQuantizationParity();
    CH_TEST_SUMMARY("TestUnitParity");
}
