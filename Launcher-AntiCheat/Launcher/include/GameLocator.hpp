#pragma once

// /Launcher-AntiCheat/Launcher/include/GameLocator.hpp
// Multi-store S.T.A.L.K.E.R. 2 installation detector (Steam, Xbox Game Pass, GOG)
// with deterministic --mock-game-dir override for offline CI & pre-binary testing.

#include <filesystem>
#include <string>
#include <string_view>
#include <vector>

namespace chernobyl::launcher {

enum class GameStore {
    Unknown      = 0,
    Steam        = 1,
    XboxGamePass = 2,
    GOG          = 3,
    MockOverride = 4,
};

struct GameInstallInfo {
    bool                  found = false;
    GameStore             store = GameStore::Unknown;
    std::filesystem::path rootDir{};
    std::filesystem::path exePath{};
};

class GameLocator {
public:
    /// Auto-detects S.T.A.L.K.E.R. 2 across Steam, Xbox Game Pass, and GOG,
    /// or validates `mockGameDir` when provided.
    [[nodiscard]] static GameInstallInfo locate(const std::filesystem::path& mockGameDir = {}) noexcept;

    /// Parses Steam `libraryfolders.vdf` content and returns all library root paths.
    [[nodiscard]] static std::vector<std::filesystem::path> parseSteamLibraryFoldersVdf(std::string_view vdfContent);

    /// Validates whether `rootDir` contains `Stalker2-Win64-Shipping.exe` in standard UE layout or root.
    [[nodiscard]] static std::filesystem::path findExecutableInRoot(const std::filesystem::path& rootDir) noexcept;
};

} // namespace chernobyl::launcher
