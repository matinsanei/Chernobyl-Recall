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

void testCmAndMetersConversionParity() {
    static_assert(chernobyl::net::kCmToMeters == 0.01f);
    static_assert(chernobyl::net::kMetersToCm == 100.0f);
    static_assert(chernobyl::net::cmToMeters(0.0f) == 0.0f);
    static_assert(chernobyl::net::metersToCm(0.0f) == 0.0f);
    static_assert(noexcept(chernobyl::net::cmToMeters(100.0f)));
    static_assert(noexcept(chernobyl::net::metersToCm(1.0f)));

    CH_EXPECT_NEAR(chernobyl::net::cmToMeters(100.0f), 1.0f, 1e-5f);
    CH_EXPECT_NEAR(chernobyl::net::metersToCm(1.0f), 100.0f, 1e-4f);
    CH_EXPECT_NEAR(chernobyl::net::cmToMeters(1800.0f), 18.0f, 1e-5f);
    CH_EXPECT_NEAR(chernobyl::net::metersToCm(18.0f), 1800.0f, 1e-4f);
    CH_EXPECT_NEAR(chernobyl::net::cmToMeters(-250.5f), -2.505f, 1e-5f);
    CH_EXPECT_NEAR(chernobyl::net::metersToCm(-2.505f), -250.5f, 1e-4f);

    constexpr float kSampleCm[] = {0.0f, 1.0f, 150.0f, 1800.0f, -425.75f};
    for (const float cm : kSampleCm) {
        const float roundTripCm = chernobyl::net::metersToCm(chernobyl::net::cmToMeters(cm));
        CH_EXPECT_NEAR(roundTripCm, cm, 1e-3f);
    }

    constexpr float kSampleMeters[] = {0.0f, 0.01f, 1.5f, 18.0f, -4.2575f};
    for (const float meters : kSampleMeters) {
        const float roundTripMeters = chernobyl::net::cmToMeters(chernobyl::net::metersToCm(meters));
        CH_EXPECT_NEAR(roundTripMeters, meters, 1e-5f);
    }
}

} // namespace

int main() {
    testRotationAndVelocityQuantizationParity();
    testCmAndMetersConversionParity();
    CH_TEST_SUMMARY("TestUnitParity");
}
