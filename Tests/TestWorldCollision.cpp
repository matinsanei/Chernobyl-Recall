#include "TestHarness.hpp"
#include "WorldCollision.hpp"

#include <array>
#include <cstddef>
#include <cstring>
#include <span>

using namespace chernobyl::collision;

int main() {
    std::array<Vec3f, 3> verts{{
        {0.0f, 0.0f, 0.0f},
        {100.0f, 0.0f, 0.0f},
        {0.0f, 100.0f, 0.0f},
    }};
    std::array<ColTriangle, 1> tris{{
        {0, 1, 2, Surface_Concrete, {}},
    }};
    std::array<BVHNode, 1> nodes{{
        {{{0.0f, 0.0f, 0.0f}, {100.0f, 100.0f, 0.0f}}, 0, 1U | BVHNode::kLeafFlag},
    }};

    ChColFileHeader hdr{};
    hdr.vertexCount   = 3;
    hdr.triangleCount = 1;
    hdr.bvhNodeCount  = 1;
    hdr.bvhRootIndex  = 0;

    std::array<std::byte, 4096> buf{};
    const std::size_t written = serializeChCol(buf, hdr, verts, tris, nodes);
    CH_EXPECT_TRUE(written > sizeof(ChColFileHeader));

    const std::span<const std::byte> validSpan(buf.data(), written);
    CH_EXPECT_EQ(validateChColBuffer(validSpan), ChColValidationStatus::Valid);

    // 1. Buffer smaller than header
    CH_EXPECT_EQ(validateChColBuffer(validSpan.subspan(0, 16)), ChColValidationStatus::BufferTooSmall);

    // 2. Truncated payload
    CH_EXPECT_EQ(validateChColBuffer(validSpan.subspan(0, written - 4)), ChColValidationStatus::TruncatedPayload);

    // 3. Corrupted magic bytes
    {
        auto copy = buf;
        copy[0] = std::byte{0x00};
        CH_EXPECT_EQ(validateChColBuffer(std::span<const std::byte>(copy.data(), written)),
                     ChColValidationStatus::InvalidMagic);
    }

    // 4. Unsupported version
    {
        auto copy = buf;
        ChColFileHeader badVer{};
        std::memcpy(&badVer, copy.data(), sizeof(badVer));
        badVer.version = 99;
        std::memcpy(copy.data(), &badVer, sizeof(badVer));
        CH_EXPECT_EQ(validateChColBuffer(std::span<const std::byte>(copy.data(), written)),
                     ChColValidationStatus::UnsupportedVersion);
    }

    // 5. Checksum mismatch on bit-flip inside vertex payload
    {
        auto copy = buf;
        copy[sizeof(ChColFileHeader) + 2] ^= std::byte{0x01};
        CH_EXPECT_EQ(validateChColBuffer(std::span<const std::byte>(copy.data(), written)),
                     ChColValidationStatus::ChecksumMismatch);
    }

    // 6. Out-of-bounds triangle index
    {
        std::array<ColTriangle, 1> badTris{{
            {0, 1, 99, Surface_Concrete, {}},
        }};
        std::array<std::byte, 4096> badBuf{};
        const std::size_t bw = serializeChCol(badBuf, hdr, verts, badTris, nodes);
        CH_EXPECT_EQ(validateChColBuffer(std::span<const std::byte>(badBuf.data(), bw)),
                     ChColValidationStatus::InvalidTriangleIndex);
    }

    // 7. Invalid BVH root index
    {
        ChColFileHeader badRoot = hdr;
        badRoot.bvhRootIndex = 5;
        std::array<std::byte, 4096> badBuf{};
        const std::size_t bw = serializeChCol(badBuf, badRoot, verts, tris, nodes);
        CH_EXPECT_EQ(validateChColBuffer(std::span<const std::byte>(badBuf.data(), bw)),
                     ChColValidationStatus::InvalidBVHNode);
    }

    CH_TEST_SUMMARY("TestWorldCollision");
}
