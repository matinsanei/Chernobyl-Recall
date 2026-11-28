#include "NetworkPackets.hpp"
#include "WorldCollision.hpp"

// CollisionDumper.cpp — UE4SS Client-Mod utility
// Triggered via UE4SS console: /dump_col <radius_in_meters>
// Iterates loaded UStaticMeshComponent + ALandscape AABBs around the local player
// and exports a simplified .chcol binary to %LOCALAPPDATA%\ChornobylRecall\arena.chcol.
//
// All game-specific property names are tagged:
//   // TODO: [VERIFY_DUMPER7_PROPERTY_NAME]
// for verification once Dumper-7 CppSDK is generated.

#include <Mod/CppUserModBase.hpp>
#include <Unreal/UObjectGlobals.hpp>
#include <Unreal/UObject.hpp>
#include <Unreal/UFunction.hpp>
#include <Unreal/UClass.hpp>

#ifdef _WIN32
#include <Windows.h>
#include <ShlObj.h>
#endif

#include <array>
#include <cstddef>
#include <cstdio>
#include <cstring>

namespace chornobyl::client {

using namespace collision;

class CollisionDumper {
public:
    /// Entry point; call from ModMain console command handler.
    static void dumpCollision(float radiusCm) noexcept {
        CollisionDumper dumper;
        dumper.collectWorldGeometry(radiusCm);
        dumper.writeChColFile();
    }

private:
    // Fixed-size output buffers (zero heap allocations)
    std::array<Vec3f,       8192>  vertices_{};
    std::array<ColTriangle, 4096>  triangles_{};
    uint32_t vtxCount_ = 0;
    uint32_t triCount_ = 0;
    MapCropBounds cropBounds_{};

    uint32_t addVertex(Vec3f v) noexcept {
        if (vtxCount_ >= vertices_.size()) {
            return vtxCount_ > 0 ? vtxCount_ - 1 : 0;
        }
        vertices_[vtxCount_] = v;
        return vtxCount_++;
    }

    void addAABB(Vec3f mn, Vec3f mx, uint8_t flags) noexcept {
        if (triCount_ + 12 > triangles_.size() || vtxCount_ + 8 > vertices_.size()) {
            return;
        }
        // 8 corner vertices
        const uint32_t i000 = addVertex({mn.x, mn.y, mn.z});
        const uint32_t i100 = addVertex({mx.x, mn.y, mn.z});
        const uint32_t i110 = addVertex({mx.x, mx.y, mn.z});
        const uint32_t i010 = addVertex({mn.x, mx.y, mn.z});
        const uint32_t i001 = addVertex({mn.x, mn.y, mx.z});
        const uint32_t i101 = addVertex({mx.x, mn.y, mx.z});
        const uint32_t i111 = addVertex({mx.x, mx.y, mx.z});
        const uint32_t i011 = addVertex({mn.x, mx.y, mx.z});

        auto tri = [&](uint32_t a, uint32_t b, uint32_t c) noexcept {
            if (triCount_ < triangles_.size()) {
                triangles_[triCount_++] = {a, b, c, flags, {}};
            }
        };
        // Bottom, Top, Front, Back, Left, Right
        tri(i000,i100,i110); tri(i000,i110,i010);
        tri(i001,i011,i111); tri(i001,i111,i101);
        tri(i000,i001,i101); tri(i000,i101,i100);
        tri(i010,i110,i111); tri(i010,i111,i011);
        tri(i000,i010,i011); tri(i000,i011,i001);
        tri(i100,i101,i111); tri(i100,i111,i110);
    }

    void collectWorldGeometry(float radiusCm) noexcept {
        RC::Unreal::UObject* player = RC::Unreal::UObjectGlobals::FindFirstOf(STR("BP_Stalker2Character_C"));

        struct UeVector { double x, y, z; };
        Vec3f playerPos{};
        if (player != nullptr) {
            if (auto** root = player->GetValuePtrByPropertyName<RC::Unreal::UObject*>(STR("RootComponent"))) {
                if (*root != nullptr) {
                    if (auto* loc = (*root)->GetValuePtrByPropertyName<UeVector>(STR("RelativeLocation"))) {
                        playerPos = {
                            static_cast<float>(loc->x),
                            static_cast<float>(loc->y),
                            static_cast<float>(loc->z),
                        };
                    }
                }
            }
        }

        cropBounds_.activeSector = {
            {playerPos.x - radiusCm, playerPos.y - radiusCm, -200.0f},
            {playerPos.x + radiusCm, playerPos.y + radiusCm, 10000.0f},
        };
        cropBounds_.safeZoneCenter   = playerPos;
        cropBounds_.killBorderWidthCm = 2000.0f;

        // Iterate all UStaticMeshComponents in the world
        // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Confirm TObjectIterator<UStaticMeshComponent> usage in UE4SS 5.5.4
        RC::Unreal::UObjectGlobals::ForEachUObject([&](RC::Unreal::UObject* obj, [[maybe_unused]] int32_t chunk, [[maybe_unused]] int32_t idx) {
            if (obj == nullptr) {
                return RC::LoopAction::Continue;
            }

            const std::wstring_view name = obj->GetClassPrivate() != nullptr
                ? obj->GetClassPrivate()->GetNamePrivate().ToString()
                : std::wstring_view{};

            const bool isMesh      = (name.find(L"StaticMeshComponent") != std::wstring_view::npos);
            const bool isLandscape = (name.find(L"LandscapeComponent") != std::wstring_view::npos);

            if (!isMesh && !isLandscape) {
                return RC::LoopAction::Continue;
            }

            struct UeBox { UeVector min, max; };
            // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Confirm Bounds.BoxExtent / LocalBounds property path on UPrimitiveComponent
            if (auto* bounds = obj->GetValuePtrByPropertyName<UeBox>(STR("LocalBounds"))) {
                const Vec3f mn{
                    static_cast<float>(bounds->min.x),
                    static_cast<float>(bounds->min.y),
                    static_cast<float>(bounds->min.z),
                };
                const Vec3f mx{
                    static_cast<float>(bounds->max.x),
                    static_cast<float>(bounds->max.y),
                    static_cast<float>(bounds->max.z),
                };

                // Filter to player radius
                const float cx = (mn.x + mx.x) * 0.5f - playerPos.x;
                const float cy = (mn.y + mx.y) * 0.5f - playerPos.y;
                if (cx*cx + cy*cy > radiusCm * radiusCm) {
                    return RC::LoopAction::Continue;
                }

                const uint8_t flags = isLandscape ? Surface_Terrain : Surface_Concrete;
                addAABB(mn, mx, flags);
            }

            return RC::LoopAction::Continue;
        });
    }

    void writeChColFile() noexcept {
        if (triCount_ == 0) {
            std::printf("[CollisionDumper] No geometry collected.\n");
            return;
        }

#ifdef _WIN32
        wchar_t appDataPath[MAX_PATH]{};
        SHGetFolderPathW(nullptr, CSIDL_LOCAL_APPDATA, nullptr, 0, appDataPath);
        wchar_t outPath[MAX_PATH]{};
        std::swprintf(outPath, MAX_PATH, L"%s\\ChornobylRecall\\arena.chcol", appDataPath);
        CreateDirectoryW(outPath, nullptr); // best-effort

        ChColFileHeader header{};
        header.vertexCount   = vtxCount_;
        header.triangleCount = triCount_;
        header.bvhNodeCount  = 0; // Server rebuilds BVH at load time
        header.bvhRootIndex  = 0;
        header.cropBounds    = cropBounds_;

        // Stack buffer for small files; larger files would need mmap on target system.
        // We rely on Windows writing to disk rather than a heap buffer.
        HANDLE hFile = CreateFileW(outPath, GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (hFile == INVALID_HANDLE_VALUE) {
            std::printf("[CollisionDumper] Failed to open output file.\n");
            return;
        }

        DWORD written = 0;
        WriteFile(hFile, &header, sizeof(header), &written, nullptr);
        WriteFile(hFile, vertices_.data(),  vtxCount_  * sizeof(Vec3f),       &written, nullptr);
        WriteFile(hFile, triangles_.data(), triCount_  * sizeof(ColTriangle),  &written, nullptr);
        CloseHandle(hFile);

        std::printf("[CollisionDumper] Written %u vertices, %u triangles to arena.chcol\n",
                    vtxCount_, triCount_);
#else
        std::printf("[CollisionDumper] File output requires Windows.\n");
#endif
    }
};

} // namespace chornobyl::client
