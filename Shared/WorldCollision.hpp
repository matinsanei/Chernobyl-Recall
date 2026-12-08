#pragma once

// /Shared/WorldCollision.hpp
// Zero-allocation, memory-mappable .chcol (Chernobyl Collision Map) binary format.
// This header is shared by /Dedicated-Server and /Client-Mod/CollisionDumper.
// No platform headers, no heap allocations, no UE or ENet includes.

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <span>
#include <type_traits>

namespace chernobyl::collision {

// ---------------------------------------------------------------------------
// File identity & limits
// ---------------------------------------------------------------------------
inline constexpr uint32_t kChColMagic       = 0x43484F43U; // 'CHOC'
inline constexpr uint16_t kChColVersion     = 1;
inline constexpr uint32_t kMaxTriangles     = 262144; // 256 k triangles
inline constexpr uint32_t kMaxBVHNodes      = 524288; // 512 k BVH nodes
inline constexpr uint32_t kMaxVertices      = 786432; // 768 k vertices (3 × tris)
inline constexpr float    kRayEpsilon       = 0.001f;
inline constexpr float    kGroundSnapDownCm = 50000.0f; // Max downward snap 500 m

// ---------------------------------------------------------------------------
// Surface material flags (packed into triangle metadata)
// ---------------------------------------------------------------------------
enum SurfaceFlags : uint8_t {
    Surface_Default     = 0,
    Surface_Terrain     = 1 << 0,
    Surface_Concrete    = 1 << 1,
    Surface_Metal       = 1 << 2,
    Surface_Wood        = 1 << 3,
    Surface_Water       = 1 << 4,
    Surface_NoBulletPen = 1 << 5, // Blocks all projectiles regardless of weapon
};

// Penetration resistance per surface (mm of steel equivalent).
// Bullets with weapon_pen > surface_pen_resistance pass through.
inline constexpr uint8_t kPenResistance[] = {
    0,  // Default
    10, // Terrain
    35, // Concrete
    20, // Metal
    8,  // Wood
    0,  // Water
    255,// NoBulletPen (absolute block)
};

// ---------------------------------------------------------------------------
// Primitive types (all #pragma pack(push,1), static_assert-verified)
// ---------------------------------------------------------------------------
#pragma pack(push, 1)

struct Vec3f {
    float x = 0.0f, y = 0.0f, z = 0.0f;

    [[nodiscard]] constexpr Vec3f operator+(const Vec3f& o) const noexcept { return {x+o.x, y+o.y, z+o.z}; }
    [[nodiscard]] constexpr Vec3f operator-(const Vec3f& o) const noexcept { return {x-o.x, y-o.y, z-o.z}; }
    [[nodiscard]] constexpr Vec3f operator*(float t)        const noexcept { return {x*t, y*t, z*t}; }
    [[nodiscard]] constexpr float dot(const Vec3f& o)       const noexcept { return x*o.x + y*o.y + z*o.z; }
    [[nodiscard]] constexpr Vec3f cross(const Vec3f& o)     const noexcept {
        return { y*o.z - z*o.y, z*o.x - x*o.z, x*o.y - y*o.x };
    }
    [[nodiscard]] constexpr Vec3f min(const Vec3f& o) const noexcept {
        return { x < o.x ? x : o.x, y < o.y ? y : o.y, z < o.z ? z : o.z };
    }
    [[nodiscard]] constexpr Vec3f max(const Vec3f& o) const noexcept {
        return { x > o.x ? x : o.x, y > o.y ? y : o.y, z > o.z ? z : o.z };
    }
};
static_assert(sizeof(Vec3f) == 12);

/// Axis-Aligned Bounding Box (AABB) with slab-test support (24 bytes).
struct AABB {
    Vec3f minPt{};
    Vec3f maxPt{};

    [[nodiscard]] constexpr Vec3f center()  const noexcept { return (minPt + maxPt) * 0.5f; }
    [[nodiscard]] constexpr Vec3f extents() const noexcept { return (maxPt - minPt) * 0.5f; }

    [[nodiscard]] constexpr bool contains(const Vec3f& p) const noexcept {
        return p.x >= minPt.x && p.x <= maxPt.x &&
               p.y >= minPt.y && p.y <= maxPt.y &&
               p.z >= minPt.z && p.z <= maxPt.z;
    }

    /// Williams et al. slab AABB-ray test; returns true if ray [origin, origin+dir*maxT] intersects.
    [[nodiscard]] bool rayIntersects(const Vec3f& origin, const Vec3f& invDir, float maxT) const noexcept {
        float tMin = 0.0f;
        float tMax = maxT;
        for (int i = 0; i < 3; ++i) {
            const float* mn = &minPt.x;
            const float* mx = &maxPt.x;
            const float* o  = &origin.x;
            const float* id = &invDir.x;
            const float t0 = (mn[i] - o[i]) * id[i];
            const float t1 = (mx[i] - o[i]) * id[i];
            tMin = (t0 < t1 ? t0 : t1) > tMin ? (t0 < t1 ? t0 : t1) : tMin;
            tMax = (t0 > t1 ? t0 : t1) < tMax ? (t0 > t1 ? t0 : t1) : tMax;
        }
        return tMin <= tMax;
    }

    void expand(const Vec3f& p) noexcept {
        minPt = minPt.min(p);
        maxPt = maxPt.max(p);
    }
    void expand(const AABB& o) noexcept {
        minPt = minPt.min(o.minPt);
        maxPt = maxPt.max(o.maxPt);
    }
    static AABB makeEmpty() noexcept {
        return { {1e30f,1e30f,1e30f}, {-1e30f,-1e30f,-1e30f} };
    }
};
static_assert(sizeof(AABB) == 24);

/// Compact flat triangle (12-byte indices into vertex array + 1-byte surface flags).
struct ColTriangle {
    uint32_t v0 = 0;
    uint32_t v1 = 0;
    uint32_t v2 = 0;
    uint8_t  surfaceFlags = Surface_Default;
    uint8_t  padding[3]{};
};
static_assert(sizeof(ColTriangle) == 16);

/// BVH node: internal nodes store left/right child indices; leaves store triangle range.
struct BVHNode {
    AABB     bounds{};
    uint32_t left          = 0; // child index (internal) or first triangle index (leaf)
    uint32_t right         = 0; // child index (internal) or triangle count | 0x80000000 (leaf flag)
    static constexpr uint32_t kLeafFlag = 0x80000000U;
    [[nodiscard]] bool isLeaf()     const noexcept { return (right & kLeafFlag) != 0; }
    [[nodiscard]] uint32_t triStart()  const noexcept { return left; }
    [[nodiscard]] uint32_t triCount()  const noexcept { return right & ~kLeafFlag; }
};
static_assert(sizeof(BVHNode) == 32);

/// Map crop bounding box and playzone metadata (40 bytes).
struct MapCropBounds {
    AABB   activeSector{};        // Hard outer play-zone boundary (UE centimetres)
    Vec3f  safeZoneCenter{};      // Current emission shrink center reference
    float  killBorderWidthCm = 0; // Radiation lethality margin outside activeSector
};
static_assert(sizeof(MapCropBounds) == 40);

/// .chcol file header. Followed by vertex, triangle, and BVH arrays.
/// Size = 4+2+2+4+4+4+4+4 + sizeof(MapCropBounds) = 28 + 40 = 68 bytes.
struct ChColFileHeader {
    uint32_t magic           = kChColMagic;
    uint16_t version         = kChColVersion;
    uint16_t flags           = 0;
    uint32_t vertexCount     = 0;
    uint32_t triangleCount   = 0;
    uint32_t bvhNodeCount    = 0;
    uint32_t bvhRootIndex    = 0;
    uint32_t payloadChecksum = 0; // FNV-1a checksum over vertices + triangles + bvhNodes
    MapCropBounds cropBounds{};
};
static_assert(sizeof(ChColFileHeader) == 68);
static_assert(alignof(ChColFileHeader) == 1);

/// Raycast result (hit query output).
/// Layout with #pragma pack(1): uint8_t(1)+float(4)+Vec3f(12)+Vec3f(12)+uint32_t(4)+uint8_t(1) = 34 bytes.
struct RayHit {
    uint8_t  hit          = 0;     // 1 = hit, 0 = miss (uint8_t avoids bool padding issues)
    float    t            = 0.0f;  // Distance along ray (cm)
    Vec3f    hitPoint{};
    Vec3f    hitNormal{};
    uint32_t triangleIndex = 0;
    uint8_t  surfaceFlags  = Surface_Default;
};
static_assert(sizeof(RayHit) == 34);

#pragma pack(pop)

static_assert(std::is_trivially_copyable_v<ColTriangle>);
static_assert(std::is_trivially_copyable_v<BVHNode>);
static_assert(std::is_trivially_copyable_v<MapCropBounds>);
static_assert(std::is_trivially_copyable_v<ChColFileHeader>);
static_assert(std::is_trivially_copyable_v<RayHit>);

// ---------------------------------------------------------------------------
// .chcol binary layout (memory-mappable, little-endian):
//   [ChColFileHeader]                              92 bytes
//   [Vec3f vertices[header.vertexCount]]           12 * N bytes
//   [ColTriangle triangles[header.triangleCount]]  16 * N bytes
//   [BVHNode bvhNodes[header.bvhNodeCount]]        32 * N bytes
// ---------------------------------------------------------------------------

enum class ChColValidationStatus : uint8_t {
    Valid                = 0,
    BufferTooSmall       = 1,
    InvalidMagic         = 2,
    UnsupportedVersion   = 3,
    CountsOutOfBounds    = 4,
    TruncatedPayload     = 5,
    ChecksumMismatch     = 6,
    InvalidTriangleIndex = 7,
    InvalidBVHNode       = 8,
};

/// Computes deterministic FNV-1a 32-bit checksum over raw payload bytes.
[[nodiscard]] inline uint32_t computeChColPayloadChecksum(std::span<const std::byte> payloadBytes) noexcept {
    uint32_t h = 2166136261U;
    for (const std::byte b : payloadBytes) {
        h ^= static_cast<uint8_t>(b);
        h *= 16777619U;
    }
    return h;
}

/// Strict validator for memory-mapped .chcol collision files (zero heap allocations).
[[nodiscard]] inline ChColValidationStatus validateChColBuffer(
    std::span<const std::byte> data,
    uint32_t maxVertices  = kMaxVertices,
    uint32_t maxTriangles = kMaxTriangles,
    uint32_t maxBVHNodes  = kMaxBVHNodes) noexcept
{
    if (data.size() < sizeof(ChColFileHeader)) {
        return ChColValidationStatus::BufferTooSmall;
    }

    ChColFileHeader header{};
    std::memcpy(&header, data.data(), sizeof(ChColFileHeader));

    if (header.magic != kChColMagic) {
        return ChColValidationStatus::InvalidMagic;
    }
    if (header.version != kChColVersion) {
        return ChColValidationStatus::UnsupportedVersion;
    }
    if (header.vertexCount == 0 || header.vertexCount > maxVertices ||
        header.triangleCount == 0 || header.triangleCount > maxTriangles ||
        header.bvhNodeCount > maxBVHNodes)
    {
        return ChColValidationStatus::CountsOutOfBounds;
    }
    if (header.bvhNodeCount > 0 && header.bvhRootIndex >= header.bvhNodeCount) {
        return ChColValidationStatus::InvalidBVHNode;
    }

    const uint64_t payloadSize64 =
        static_cast<uint64_t>(header.vertexCount)   * sizeof(Vec3f) +
        static_cast<uint64_t>(header.triangleCount) * sizeof(ColTriangle) +
        static_cast<uint64_t>(header.bvhNodeCount)  * sizeof(BVHNode);
    const uint64_t expectedSize64 = sizeof(ChColFileHeader) + payloadSize64;

    if (data.size() < expectedSize64) {
        return ChColValidationStatus::TruncatedPayload;
    }

    if (header.payloadChecksum != 0) {
        const std::span<const std::byte> payloadSpan(
            data.data() + sizeof(ChColFileHeader),
            static_cast<std::size_t>(payloadSize64)
        );
        if (computeChColPayloadChecksum(payloadSpan) != header.payloadChecksum) {
            return ChColValidationStatus::ChecksumMismatch;
        }
    }

    // Verify all triangle vertex indices are within [0, vertexCount)
    const std::size_t triOffset =
        sizeof(ChColFileHeader) + static_cast<std::size_t>(header.vertexCount) * sizeof(Vec3f);
    for (uint32_t i = 0; i < header.triangleCount; ++i) {
        ColTriangle tri{};
        std::memcpy(&tri, data.data() + triOffset + static_cast<std::size_t>(i) * sizeof(ColTriangle), sizeof(ColTriangle));
        if (tri.v0 >= header.vertexCount || tri.v1 >= header.vertexCount || tri.v2 >= header.vertexCount) {
            return ChColValidationStatus::InvalidTriangleIndex;
        }
    }

    return ChColValidationStatus::Valid;
}

/// Writes a .chcol file into caller-supplied buffer. Returns bytes written, 0 on failure.
[[nodiscard]] inline std::size_t serializeChCol(
    std::span<std::byte> outBuf,
    const ChColFileHeader& header,
    std::span<const Vec3f> vertices,
    std::span<const ColTriangle> triangles,
    std::span<const BVHNode> bvhNodes) noexcept
{
    const std::size_t payloadSize =
        vertices.size()  * sizeof(Vec3f) +
        triangles.size() * sizeof(ColTriangle) +
        bvhNodes.size()  * sizeof(BVHNode);
    const std::size_t totalSize = sizeof(ChColFileHeader) + payloadSize;

    if (outBuf.size() < totalSize) {
        return 0;
    }

    std::size_t offset = sizeof(ChColFileHeader);
    std::memcpy(outBuf.data() + offset, vertices.data(), vertices.size() * sizeof(Vec3f));
    offset += vertices.size() * sizeof(Vec3f);
    std::memcpy(outBuf.data() + offset, triangles.data(), triangles.size() * sizeof(ColTriangle));
    offset += triangles.size() * sizeof(ColTriangle);
    if (!bvhNodes.empty()) {
        std::memcpy(outBuf.data() + offset, bvhNodes.data(), bvhNodes.size() * sizeof(BVHNode));
    }

    ChColFileHeader finalHeader = header;
    finalHeader.payloadChecksum = computeChColPayloadChecksum(
        std::span<const std::byte>(outBuf.data() + sizeof(ChColFileHeader), payloadSize)
    );
    std::memcpy(outBuf.data(), &finalHeader, sizeof(ChColFileHeader));
    return totalSize;
}

} // namespace chernobyl::collision
