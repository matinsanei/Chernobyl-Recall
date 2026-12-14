//! Canonical wire unit constants and zero-allocation conversion/clamping helpers
//! ensuring parity between C++20 (`Shared/NetworkPackets.hpp`, `Shared/GameTypes.hpp`,
//! `Shared/NetcodeQos.hpp`, `Dedicated-Server`) and Rust `Control-Plane`.

/// UE5 centimeters to meters conversion factor (`1 cm = 0.01 m`).
pub const CM_TO_METERS: f32 = 0.01;
/// Meters to UE5 centimeters conversion factor (`1 m = 100 cm`).
pub const METERS_TO_CM: f32 = 100.0;

/// Maximum legitimate horizontal movement speed in cm/s (`ServerCore::maxSpeedCmPerSec`).
pub const MAX_HORIZONTAL_SPEED_CM_PER_SEC: f32 = 1800.0;
/// Maximum legitimate horizontal movement speed in m/s (`18.0 m/s`).
pub const MAX_HORIZONTAL_SPEED_MPS: f32 = MAX_HORIZONTAL_SPEED_CM_PER_SEC * CM_TO_METERS;

/// Half-extent of the playable horizontal world bounds in meters (`[-4000.0, 4000.0]`).
pub const WORLD_HALF_EXTENT_METERS: f32 = 4000.0;
/// Half-extent of the playable horizontal world bounds in UE5 centimeters (`[-400000.0, 400000.0]`).
pub const WORLD_HALF_EXTENT_CM: f32 = WORLD_HALF_EXTENT_METERS * METERS_TO_CM;
/// Minimum world Z coordinate in meters.
pub const WORLD_MIN_Z_METERS: f32 = -500.0;
/// Maximum world Z coordinate in meters.
pub const WORLD_MAX_Z_METERS: f32 = 2000.0;
/// Minimum world Z coordinate in UE5 centimeters.
pub const WORLD_MIN_Z_CM: f32 = WORLD_MIN_Z_METERS * METERS_TO_CM;
/// Maximum world Z coordinate in UE5 centimeters.
pub const WORLD_MAX_Z_CM: f32 = WORLD_MAX_Z_METERS * METERS_TO_CM;

/// Player capsule radius in UE5 centimeters (`LagCompensator::kPlayerCapsuleRadiusCm`).
pub const PLAYER_CAPSULE_RADIUS_CM: f32 = 42.0;
/// Player capsule radius in meters (`0.42 m`).
pub const PLAYER_CAPSULE_RADIUS_METERS: f32 = PLAYER_CAPSULE_RADIUS_CM * CM_TO_METERS;
/// Hit detection radius in meters used by `LobbyEngine`.
pub const HIT_RADIUS_METERS: f32 = 0.75;
/// Hit detection radius in UE5 centimeters (`75 cm`).
pub const HIT_RADIUS_CM: f32 = HIT_RADIUS_METERS * METERS_TO_CM;
/// Maximum loot interaction distance in UE5 centimeters (`GameTypes::kLootInteractMaxDistCm`).
pub const LOOT_INTERACT_MAX_DIST_CM: f32 = 350.0;
/// Maximum loot interaction distance in meters (`3.5 m`).
pub const LOOT_INTERACT_MAX_DIST_METERS: f32 = LOOT_INTERACT_MAX_DIST_CM * CM_TO_METERS;

/// Full-tick-rate AOI radius in UE5 centimeters (`NetcodeQos::kInterestNearRadiusCm`).
pub const INTEREST_NEAR_RADIUS_CM: f32 = 2500.0;
/// Medium-rate AOI radius in UE5 centimeters (`NetcodeQos::kInterestMidRadiusCm`).
pub const INTEREST_MID_RADIUS_CM: f32 = 15_000.0;
/// Culling AOI radius in UE5 centimeters (`NetcodeQos::kInterestCullRadiusCm`).
pub const INTEREST_CULL_RADIUS_CM: f32 = 200_000.0;
/// Full-tick-rate AOI radius in meters (`25 m`).
pub const INTEREST_NEAR_RADIUS_METERS: f32 = INTEREST_NEAR_RADIUS_CM * CM_TO_METERS;
/// Medium-rate AOI radius in meters (`150 m`).
pub const INTEREST_MID_RADIUS_METERS: f32 = INTEREST_MID_RADIUS_CM * CM_TO_METERS;
/// Culling AOI radius in meters (`2000 m`).
pub const INTEREST_CULL_RADIUS_METERS: f32 = INTEREST_CULL_RADIUS_CM * CM_TO_METERS;

/// Converts a scalar distance/coordinate from UE5 centimeters to meters.
#[inline]
pub const fn cm_to_meters(cm: f32) -> f32 {
    cm * CM_TO_METERS
}

/// Converts a scalar distance/coordinate from meters to UE5 centimeters.
#[inline]
pub const fn meters_to_cm(meters: f32) -> f32 {
    meters * METERS_TO_CM
}

/// Converts a 3D vector from UE5 centimeters to meters.
#[inline]
pub const fn vec3_cm_to_meters(v: [f32; 3]) -> [f32; 3] {
    [
        v[0] * CM_TO_METERS,
        v[1] * CM_TO_METERS,
        v[2] * CM_TO_METERS,
    ]
}

/// Converts a 3D vector from meters to UE5 centimeters.
#[inline]
pub const fn vec3_meters_to_cm(v: [f32; 3]) -> [f32; 3] {
    [
        v[0] * METERS_TO_CM,
        v[1] * METERS_TO_CM,
        v[2] * METERS_TO_CM,
    ]
}

#[inline]
fn clamp_finite(v: f32, min: f32, max: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        0.0
    }
}

/// Clamps horizontal world coordinates `(x, y)` in meters to `[-WORLD_HALF_EXTENT_METERS, WORLD_HALF_EXTENT_METERS]`.
/// Non-finite values (`NaN`, `+/-inf`) are sanitized to `0.0`.
#[inline]
pub fn clamp_world_xy(x_m: f32, y_m: f32) -> (f32, f32) {
    (
        clamp_finite(x_m, -WORLD_HALF_EXTENT_METERS, WORLD_HALF_EXTENT_METERS),
        clamp_finite(y_m, -WORLD_HALF_EXTENT_METERS, WORLD_HALF_EXTENT_METERS),
    )
}

/// Clamps horizontal world coordinates `(x, y)` in UE5 centimeters to `[-WORLD_HALF_EXTENT_CM, WORLD_HALF_EXTENT_CM]`.
/// Non-finite values (`NaN`, `+/-inf`) are sanitized to `0.0`.
#[inline]
pub fn clamp_world_xy_cm(x_cm: f32, y_cm: f32) -> (f32, f32) {
    (
        clamp_finite(x_cm, -WORLD_HALF_EXTENT_CM, WORLD_HALF_EXTENT_CM),
        clamp_finite(y_cm, -WORLD_HALF_EXTENT_CM, WORLD_HALF_EXTENT_CM),
    )
}

/// Clamps 3D world coordinates `(x, y, z)` in meters to canonical playable bounds.
/// Non-finite values (`NaN`, `+/-inf`) are sanitized to `0.0`.
#[inline]
pub fn clamp_world_xyz(x_m: f32, y_m: f32, z_m: f32) -> (f32, f32, f32) {
    (
        clamp_finite(x_m, -WORLD_HALF_EXTENT_METERS, WORLD_HALF_EXTENT_METERS),
        clamp_finite(y_m, -WORLD_HALF_EXTENT_METERS, WORLD_HALF_EXTENT_METERS),
        clamp_finite(z_m, WORLD_MIN_Z_METERS, WORLD_MAX_Z_METERS),
    )
}

/// Quantizes a yaw angle in degrees to `u16`, matching `chernobyl::net::quantizeYaw` in `Shared/NetworkPackets.hpp`.
#[inline]
pub fn quantize_yaw(yaw_degrees: f32) -> u16 {
    if !yaw_degrees.is_finite() {
        return 0;
    }
    let mut wrapped = yaw_degrees - 360.0 * ((yaw_degrees / 360.0) as i32 as f32);
    if wrapped < 0.0 {
        wrapped += 360.0;
    }
    ((wrapped / 360.0) * 65535.0 + 0.5) as u16
}

/// Dequantizes a `u16` yaw value back to degrees, matching `chernobyl::net::dequantizeYaw`.
#[inline]
pub fn dequantize_yaw(q: u16) -> f32 {
    (q as f32 / 65535.0) * 360.0
}

/// Quantizes a pitch angle in degrees (`[-90.0, 90.0]`) to `u16`, matching `chernobyl::net::quantizePitch`.
#[inline]
pub fn quantize_pitch(pitch_degrees: f32) -> u16 {
    if pitch_degrees.is_nan() {
        return 0;
    }
    let clamped = pitch_degrees.clamp(-90.0, 90.0);
    (((clamped + 90.0) / 180.0) * 65535.0 + 0.5) as u16
}

/// Dequantizes a `u16` pitch value back to degrees, matching `chernobyl::net::dequantizePitch`.
#[inline]
pub fn dequantize_pitch(q: u16) -> f32 {
    (q as f32 / 65535.0) * 180.0 - 90.0
}

/// Quantizes a 3D velocity vector (in cm/s) into `i16` clamped to `[-32767, 32767]`,
/// matching `chernobyl::net::quantizeVelocity` in `Shared/NetworkPackets.hpp`.
#[inline]
pub fn quantize_velocity(vx: f32, vy: f32, vz: f32) -> [i16; 3] {
    #[inline]
    fn clamp_i16(v: f32) -> i16 {
        if v.is_nan() {
            return 0;
        }
        if v > 32767.0 {
            32767
        } else if v < -32767.0 {
            -32767
        } else {
            v as i16
        }
    }
    [clamp_i16(vx), clamp_i16(vy), clamp_i16(vz)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canonical_unit_constants_match_cpp() {
        assert!((CM_TO_METERS - 0.01).abs() < f32::EPSILON);
        assert!((METERS_TO_CM - 100.0).abs() < f32::EPSILON);
        assert!((MAX_HORIZONTAL_SPEED_CM_PER_SEC - 1800.0).abs() < f32::EPSILON);
        assert!((MAX_HORIZONTAL_SPEED_MPS - 18.0).abs() < f32::EPSILON);

        assert!((WORLD_HALF_EXTENT_METERS - 4000.0).abs() < f32::EPSILON);
        assert!((WORLD_HALF_EXTENT_CM - 400_000.0).abs() < f32::EPSILON);
        assert!((WORLD_MIN_Z_METERS - (-500.0)).abs() < f32::EPSILON);
        assert!((WORLD_MAX_Z_METERS - 2000.0).abs() < f32::EPSILON);

        assert!((PLAYER_CAPSULE_RADIUS_CM - 42.0).abs() < f32::EPSILON);
        assert!((PLAYER_CAPSULE_RADIUS_METERS - 0.42).abs() < 1e-6);
        assert!((HIT_RADIUS_METERS - 0.75).abs() < f32::EPSILON);
        assert!((HIT_RADIUS_CM - 75.0).abs() < f32::EPSILON);
        assert!((LOOT_INTERACT_MAX_DIST_CM - 350.0).abs() < f32::EPSILON);
        assert!((LOOT_INTERACT_MAX_DIST_METERS - 3.5).abs() < 1e-6);

        assert!((INTEREST_NEAR_RADIUS_CM - 2500.0).abs() < f32::EPSILON);
        assert!((INTEREST_MID_RADIUS_CM - 15_000.0).abs() < f32::EPSILON);
        assert!((INTEREST_CULL_RADIUS_CM - 200_000.0).abs() < f32::EPSILON);
        assert!((INTEREST_NEAR_RADIUS_METERS - 25.0).abs() < f32::EPSILON);
        assert!((INTEREST_MID_RADIUS_METERS - 150.0).abs() < f32::EPSILON);
        assert!((INTEREST_CULL_RADIUS_METERS - 2000.0).abs() < f32::EPSILON);
    }

    #[test]
    fn test_cm_meters_roundtrip_and_vec3() {
        assert!((cm_to_meters(1800.0) - 18.0).abs() < 1e-5);
        assert!((meters_to_cm(18.0) - 1800.0).abs() < 1e-3);

        let v_m = vec3_cm_to_meters([42_000.0, -45_000.0, 350.0]);
        assert!((v_m[0] - 420.0).abs() < 1e-4);
        assert!((v_m[1] - (-450.0)).abs() < 1e-4);
        assert!((v_m[2] - 3.5).abs() < 1e-5);

        let v_cm = vec3_meters_to_cm(v_m);
        assert!((v_cm[0] - 42_000.0).abs() < 1e-2);
        assert!((v_cm[1] - (-45_000.0)).abs() < 1e-2);
        assert!((v_cm[2] - 350.0).abs() < 1e-2);
    }

    #[test]
    fn test_world_bounds_clamping() {
        assert_eq!(clamp_world_xy(5000.0, -5000.0), (4000.0, -4000.0));
        assert_eq!(clamp_world_xy(420.0, -450.0), (420.0, -450.0));
        assert_eq!(
            clamp_world_xy_cm(500_000.0, -500_000.0),
            (400_000.0, -400_000.0)
        );
        assert_eq!(
            clamp_world_xyz(4500.0, -4500.0, 3000.0),
            (4000.0, -4000.0, 2000.0)
        );
        assert_eq!(clamp_world_xyz(0.0, 0.0, -900.0), (0.0, 0.0, -500.0));
        assert_eq!(clamp_world_xy(f32::NAN, f32::INFINITY), (0.0, 0.0));
    }

    #[test]
    fn test_rotation_and_velocity_quantization_parity() {
        let q_yaw = quantize_yaw(180.0);
        let yaw = dequantize_yaw(q_yaw);
        assert!((yaw - 180.0).abs() < 0.1);

        let q_yaw_neg = quantize_yaw(-90.0);
        let yaw_neg = dequantize_yaw(q_yaw_neg);
        assert!((yaw_neg - 270.0).abs() < 0.1);

        let q_pitch = quantize_pitch(-45.0);
        let pitch = dequantize_pitch(q_pitch);
        assert!((pitch - (-45.0)).abs() < 0.1);

        let q_pitch_clamped = quantize_pitch(120.0);
        let pitch_clamped = dequantize_pitch(q_pitch_clamped);
        assert!((pitch_clamped - 90.0).abs() < 0.1);

        let vel = quantize_velocity(1450.0, -600.0, 0.0);
        assert_eq!(vel, [1450, -600, 0]);

        let vel_clamped = quantize_velocity(40_000.0, -40_000.0, 100.0);
        assert_eq!(vel_clamped, [32767, -32767, 100]);

        // Infinity saturation & NaN sanitization parity with Shared/NetworkPackets.hpp
        assert_eq!(quantize_pitch(f32::INFINITY), 65535);
        assert_eq!(quantize_pitch(f32::NEG_INFINITY), 0);
        assert_eq!(quantize_pitch(f32::NAN), 0);
        assert_eq!(
            quantize_velocity(f32::INFINITY, f32::NEG_INFINITY, 1.0),
            [32767, -32767, 1]
        );
        assert_eq!(quantize_velocity(f32::NAN, f32::NAN, 1.0), [0, 0, 1]);
    }
}
