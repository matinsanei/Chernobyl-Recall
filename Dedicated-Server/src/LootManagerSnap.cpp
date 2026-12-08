#include "LootManager.hpp"
#include "WorldCollision.hpp"

#include <cstddef>

namespace chernobyl::server {

void LootManager::snapLootToSurfaces(std::function<float(chernobyl::collision::Vec3f)> snapFn) noexcept {
    for (std::size_t i = 0; i < activeCount_; ++i) {
        net::WorldLootItem& item = items_[i];
        const float snapped = snapFn({item.x, item.y, item.z + 50.0f}); // Offset up 50cm before snap
        item.z = snapped;
    }
}

} // namespace chernobyl::server
