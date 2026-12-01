#include "GameLocator.hpp"

#include <fstream>
#include <sstream>

#ifdef _WIN32
#include <Windows.h>
#endif

namespace chornobyl::launcher {

namespace {

constexpr const char* kRelShippingExe = "Stalker2/Binaries/Win64/Stalker2-Win64-Shipping.exe";
constexpr const char* kFlatExe        = "Stalker2-Win64-Shipping.exe";

#ifdef _WIN32
[[nodiscard]] std::string readRegistryString(HKEY root, const char* subKey, const char* valueName) {
    HKEY hKey = nullptr;
    if (RegOpenKeyExA(root, subKey, 0, KEY_READ, &hKey) != ERROR_SUCCESS) {
        return {};
    }
    char buf[1024]{};
    DWORD size = sizeof(buf);
    DWORD type = 0;
    const LSTATUS st = RegQueryValueExA(hKey, valueName, nullptr, &type, reinterpret_cast<LPBYTE>(buf), &size);
    RegCloseKey(hKey);
    if (st != ERROR_SUCCESS || (type != REG_SZ && type != REG_EXPAND_SZ)) {
        return {};
    }
    return std::string(buf);
}
#endif

} // namespace

std::filesystem::path GameLocator::findExecutableInRoot(const std::filesystem::path& rootDir) noexcept {
    std::error_code ec;
    if (rootDir.empty() || !std::filesystem::exists(rootDir, ec)) {
        return {};
    }
    const std::filesystem::path ueExe = rootDir / kRelShippingExe;
    if (std::filesystem::is_regular_file(ueExe, ec)) {
        return ueExe;
    }
    const std::filesystem::path flatExe = rootDir / kFlatExe;
    if (std::filesystem::is_regular_file(flatExe, ec)) {
        return flatExe;
    }
    return {};
}

std::vector<std::filesystem::path> GameLocator::parseSteamLibraryFoldersVdf(std::string_view vdfContent) {
    std::vector<std::filesystem::path> libs;
    std::size_t pos = 0;
    while (pos < vdfContent.size()) {
        const std::size_t keyStart = vdfContent.find("\"path\"", pos);
        if (keyStart == std::string_view::npos) {
            break;
        }
        const std::size_t valQuote1 = vdfContent.find('"', keyStart + 6);
        if (valQuote1 == std::string_view::npos) break;
        const std::size_t valQuote2 = vdfContent.find('"', valQuote1 + 1);
        if (valQuote2 == std::string_view::npos) break;

        std::string raw(vdfContent.substr(valQuote1 + 1, valQuote2 - valQuote1 - 1));
        // Unescape double backslashes from VDF format
        std::string clean;
        clean.reserve(raw.size());
        for (std::size_t i = 0; i < raw.size(); ++i) {
            if (raw[i] == '\\' && i + 1 < raw.size() && raw[i + 1] == '\\') {
                clean.push_back('\\');
                ++i;
            } else {
                clean.push_back(raw[i]);
            }
        }
        if (!clean.empty()) {
            libs.emplace_back(clean);
        }
        pos = valQuote2 + 1;
    }
    return libs;
}

GameInstallInfo GameLocator::locate(const std::filesystem::path& mockGameDir) noexcept {
    try {
        if (!mockGameDir.empty()) {
            const auto exe = findExecutableInRoot(mockGameDir);
            if (!exe.empty()) {
                return GameInstallInfo{true, GameStore::MockOverride, mockGameDir, exe};
            }
            return GameInstallInfo{};
        }

#ifdef _WIN32
        // 1. Steam Registry + libraryfolders.vdf
        const std::string steamPath = readRegistryString(
            HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath"
        );
        if (!steamPath.empty()) {
            const std::filesystem::path vdfPath = std::filesystem::path(steamPath) / "steamapps" / "libraryfolders.vdf";
            std::ifstream ifs(vdfPath);
            if (ifs) {
                std::ostringstream ss;
                ss << ifs.rdbuf();
                for (const auto& lib : parseSteamLibraryFoldersVdf(ss.str())) {
                    const std::filesystem::path candidate = lib / "steamapps" / "common" / "S.T.A.L.K.E.R. 2 Heart of Chornobyl";
                    const auto exe = findExecutableInRoot(candidate);
                    if (!exe.empty()) {
                        return GameInstallInfo{true, GameStore::Steam, candidate, exe};
                    }
                }
            }
        }

        // 2. Xbox Game Pass default roots
        const char* xboxCandidates[] = {
            "C:\\XboxGames\\S.T.A.L.K.E.R. 2- Heart of Chornobyl\\Content",
            "D:\\XboxGames\\S.T.A.L.K.E.R. 2- Heart of Chornobyl\\Content",
        };
        for (const char* dir : xboxCandidates) {
            const auto exe = findExecutableInRoot(dir);
            if (!exe.empty()) {
                return GameInstallInfo{true, GameStore::XboxGamePass, dir, exe};
            }
        }

        // 3. GOG Registry
        const std::string gogPath = readRegistryString(
            HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\GOG.com\\Games\\1529883065", "path"
        );
        if (!gogPath.empty()) {
            const auto exe = findExecutableInRoot(gogPath);
            if (!exe.empty()) {
                return GameInstallInfo{true, GameStore::GOG, gogPath, exe};
            }
        }
#endif
    } catch (...) {
        return GameInstallInfo{};
    }
    return GameInstallInfo{};
}

} // namespace chornobyl::launcher
