#pragma once

// /Launcher-AntiCheat/Launcher/include/ModInstaller.hpp
// Manifest-driven atomic mod deployment and SHA-256 integrity patcher.

#include <array>
#include <cstdint>
#include <filesystem>
#include <functional>
#include <string>
#include <vector>

namespace chornobyl::launcher {

struct ModManifestEntry {
    std::filesystem::path   relativeTargetPath{};
    std::vector<uint8_t>    payloadBytes{}; // Optional in-memory/bundled payload for offline/test deployment
    std::array<uint8_t, 32> expectedSha256{};
};

struct InstallReport {
    bool        success          = false;
    std::size_t filesVerified    = 0;
    std::size_t filesRepaired    = 0;
    std::size_t bytesWritten     = 0;
    std::string statusMessage{};
};

class ModInstaller {
public:
    using ProgressCallback = std::function<void(const std::string& stage, int percent)>;

    /// Builds default Chornobyl: Recall deployment manifest (DLL, INIs, .chcol maps)
    /// from `stagingSourceDir` (or synthesizes deterministic placeholders if `synthesizeMissing` is true).
    [[nodiscard]] static std::vector<ModManifestEntry> buildDefaultManifest(
        const std::filesystem::path& stagingSourceDir,
        bool synthesizeMissing = false);

    /// Computes SHA-256 of raw byte buffer using /Shared/NetworkPackets.hpp FIPS 180-4 implementation.
    [[nodiscard]] static std::array<uint8_t, 32> sha256Bytes(const std::vector<uint8_t>& data) noexcept;

    /// Computes SHA-256 of an existing file on disk. Returns false if unreadable.
    [[nodiscard]] static bool sha256File(const std::filesystem::path& path, std::array<uint8_t, 32>& outDigest) noexcept;

    /// Verifies and atomically repairs/installs all manifest entries under `gameRootDir`.
    [[nodiscard]] static InstallReport verifyAndRepair(
        const std::filesystem::path& gameRootDir,
        const std::vector<ModManifestEntry>& manifest,
        const ProgressCallback& onProgress = nullptr) noexcept;
};

} // namespace chornobyl::launcher
