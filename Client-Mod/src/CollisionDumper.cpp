#include "NetworkPackets.hpp"
#include "WorldCollision.hpp"

// CollisionDumper.cpp — UE4SS Client-Mod utility
// Triggered via UE4SS console: /dump_col <radius_in_meters>
// Iterates loaded UStaticMeshComponent + ALandscape AABBs around the local player
// and exports a simplified .chcol binary to %LOCALAPPDATA%\ChernobylRecall\arena.chcol.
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
#include <vector>

namespace chernobyl::client {

using namespace collision;

class CollisionDumper {
public:
    CollisionDumper() {
        vertices_.reserve(100000);
        triangles_.reserve(100000);
    }

    /// Entry point; call from ModMain console command handler.
    static void dumpCollision(float radiusCm) noexcept {
        CollisionDumper dumper;
        dumper.collectWorldGeometry(radiusCm);
        dumper.writeChColFile();
    }

private:
    // Dynamic buffers for offline dumping (developer tool, outside hot tick loop)
    std::vector<Vec3f>       vertices_{};
    std::vector<ColTriangle> triangles_{};
    MapCropBounds cropBounds_{};

    uint32_t addVertex(Vec3f v) {
        const uint32_t idx = static_cast<uint32_t>(vertices_.size());
        vertices_.push_back(v);
        return idx;
    }

    void addAABB(Vec3f mn, Vec3f mx, uint8_t flags) {
        // 8 corner vertices
        const uint32_t i000 = addVertex({mn.x, mn.y, mn.z});
        const uint32_t i100 = addVertex({mx.x, mn.y, mn.z});
        const uint32_t i110 = addVertex({mx.x, mx.y, mn.z});
        const uint32_t i010 = addVertex({mn.x, mx.y, mn.z});
        const uint32_t i001 = addVertex({mn.x, mn.y, mx.z});
        const uint32_t i101 = addVertex({mx.x, mn.y, mx.z});
        const uint32_t i111 = addVertex({mx.x, mx.y, mx.z});
        const uint32_t i011 = addVertex({mn.x, mx.y, mx.z});

        auto tri = [&](uint32_t a, uint32_t b, uint32_t c) {
            triangles_.push_back(ColTriangle{a, b, c, flags, {}});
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

            // TODO: [VERIFY_DUMPER7_PROPERTY_NAME] Confirm Bounds property path on UPrimitiveComponent (FBoxSphereBounds: Origin, BoxExtent, SphereRadius)
            struct FBoxSphereBounds {
                UeVector origin;
                UeVector boxExtent;
                double sphereRadius;
            };
            if (auto* bounds = obj->GetValuePtrByPropertyName<FBoxSphereBounds>(STR("Bounds"))) {
                const Vec3f mn{
                    static_cast<float>(bounds->origin.x - bounds->boxExtent.x),
                    static_cast<float>(bounds->origin.y - bounds->boxExtent.y),
                    static_cast<float>(bounds->origin.z - bounds->boxExtent.z),
                };
                const Vec3f mx{
                    static_cast<float>(bounds->origin.x + bounds->boxExtent.x),
                    static_cast<float>(bounds->origin.y + bounds->boxExtent.y),
                    static_cast<float>(bounds->origin.z + bounds->boxExtent.z),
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
        if (triangles_.empty()) {
            std::printf("[CollisionDumper] No geometry collected.\n");
            return;
        }

#ifdef _WIN32
        wchar_t appDataPath[MAX_PATH]{};
        SHGetFolderPathW(nullptr, CSIDL_LOCAL_APPDATA, nullptr, 0, appDataPath);
        wchar_t dirPath[MAX_PATH]{};
        std::swprintf(dirPath, MAX_PATH, L"%s\\ChernobylRecall", appDataPath);
        CreateDirectoryW(dirPath, nullptr); // create parent directory first

        wchar_t outPath[MAX_PATH]{};
        std::swprintf(outPath, MAX_PATH, L"%s\\ChernobylRecall\\arena.chcol", appDataPath);

        ChColFileHeader header{};
        header.vertexCount   = static_cast<uint32_t>(vertices_.size());
        header.triangleCount = static_cast<uint32_t>(triangles_.size());
        header.bvhNodeCount  = 0; // Server rebuilds BVH at load time
        header.bvhRootIndex  = 0;
        header.cropBounds    = cropBounds_;

        HANDLE hFile = CreateFileW(outPath, GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (hFile == INVALID_HANDLE_VALUE) {
            std::printf("[CollisionDumper] Failed to open output file.\n");
            return;
        }

        DWORD written = 0;
        WriteFile(hFile, &header, sizeof(header), &written, nullptr);
        WriteFile(hFile, vertices_.data(),  static_cast<DWORD>(vertices_.size()  * sizeof(Vec3f)),       &written, nullptr);
        WriteFile(hFile, triangles_.data(), static_cast<DWORD>(triangles_.size() * sizeof(ColTriangle)), &written, nullptr);
        CloseHandle(hFile);

        std::printf("[CollisionDumper] Written %zu vertices, %zu triangles to arena.chcol\n",
                    vertices_.size(), triangles_.size());
#else
        std::printf("[CollisionDumper] File output requires Windows.\n");
#endif
    }
};

} // namespace chernobyl::client
