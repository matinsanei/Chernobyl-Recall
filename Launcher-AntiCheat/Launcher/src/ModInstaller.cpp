#include "ModInstaller.hpp"
#include "NetworkPackets.hpp"

#include <cstring>
#include <fstream>
#include <span>

namespace chornobyl::launcher {

namespace {

[[nodiscard]] bool writeFileAtomic(
    const std::filesystem::path& targetPath,
    const std::vector<uint8_t>& bytes) noexcept
{
    try {
        std::error_code ec;
        std::filesystem::create_directories(targetPath.parent_path(), ec);
        if (ec) return false;

        std::filesystem::path tmpPath = targetPath;
        tmpPath += ".chtmp";

        {
            std::ofstream ofs(tmpPath, std::ios::binary | std::ios::trunc);
            if (!ofs) return false;
            if (!bytes.empty()) {
                ofs.write(reinterpret_cast<const char*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
            }
            ofs.flush();
            if (!ofs.good()) return false;
        }

        std::filesystem::rename(tmpPath, targetPath, ec);
        if (ec) {
            std::filesystem::remove(tmpPath, ec);
            return false;
        }
        return true;
    } catch (...) {
        return false;
    }
}

[[nodiscard]] std::vector<uint8_t> readFileBytes(const std::filesystem::path& p) {
    std::ifstream ifs(p, std::ios::binary | std::ios::ate);
    if (!ifs) return {};
    const auto sz = ifs.tellg();
    if (sz <= 0) return {};
    std::vector<uint8_t> out(static_cast<std::size_t>(sz));
    ifs.seekg(0);
    ifs.read(reinterpret_cast<char*>(out.data()), sz);
    return out;
}

} // namespace

std::array<uint8_t, 32> ModInstaller::sha256Bytes(const std::vector<uint8_t>& data) noexcept {
    return chornobyl::crypto::sha256(std::span<const uint8_t>(data.data(), data.size()));
}

bool ModInstaller::sha256File(
    const std::filesystem::path& path,
    std::array<uint8_t, 32>& outDigest) noexcept
{
    try {
        std::error_code ec;
        if (!std::filesystem::is_regular_file(path, ec)) {
            return false;
        }
        const std::vector<uint8_t> data = readFileBytes(path);
        outDigest = sha256Bytes(data);
        return true;
    } catch (...) {
        return false;
    }
}

std::vector<ModManifestEntry> ModInstaller::buildDefaultManifest(
    const std::filesystem::path& stagingSourceDir,
    bool synthesizeMissing)
{
    struct TargetSpec {
        const char* sourceRel;
        const char* targetRel;
    };
    static constexpr TargetSpec kSpecs[] = {
        {"ChornobylRecall.dll",  "Stalker2/Binaries/Win64/Mods/ChornobylRecall/dlls/main.dll"},
        {"UE4SS-Settings.ini",   "Stalker2/Binaries/Win64/UE4SS-Settings.ini"},
        {"Engine.ini",           "Stalker2/Saved/Config/Windows/Engine.ini"},
        {"Pripyat.chcol",        "Stalker2/Content/ChornobylRecall/Maps/Pripyat.chcol"},
        {"DugaRadar.chcol",      "Stalker2/Content/ChornobylRecall/Maps/DugaRadar.chcol"},
        {"RedForest.chcol",      "Stalker2/Content/ChornobylRecall/Maps/RedForest.chcol"},
    };

    std::vector<ModManifestEntry> manifest;
    manifest.reserve(6);

    for (const auto& spec : kSpecs) {
        ModManifestEntry entry;
        entry.relativeTargetPath = spec.targetRel;

        const std::filesystem::path src = stagingSourceDir / spec.sourceRel;
        entry.payloadBytes = readFileBytes(src);
        if (entry.payloadBytes.empty() && synthesizeMissing) {
            const std::string tag = std::string("CHORNOBYL_STUB_") + spec.sourceRel;
            entry.payloadBytes.assign(tag.begin(), tag.end());
        }
        entry.expectedSha256 = sha256Bytes(entry.payloadBytes);
        manifest.push_back(std::move(entry));
    }

    return manifest;
}

InstallReport ModInstaller::verifyAndRepair(
    const std::filesystem::path& gameRootDir,
    const std::vector<ModManifestEntry>& manifest,
    const ProgressCallback& onProgress) noexcept
{
    InstallReport report{};
    if (gameRootDir.empty() || manifest.empty()) {
        report.statusMessage = "Invalid game directory or empty manifest.";
        return report;
    }

    const std::size_t total = manifest.size();
    for (std::size_t i = 0; i < total; ++i) {
        const ModManifestEntry& item = manifest[i];
        const std::filesystem::path dest = gameRootDir / item.relativeTargetPath;

        if (onProgress) {
            const int pct = static_cast<int>(((i + 1) * 100) / total);
            onProgress("Verifying " + item.relativeTargetPath.filename().string(), pct);
        }

        std::array<uint8_t, 32> actualDigest{};
        const bool existsAndHasHash = sha256File(dest, actualDigest);
        if (existsAndHasHash && actualDigest == item.expectedSha256) {
            ++report.filesVerified;
            continue;
        }

        if (!writeFileAtomic(dest, item.payloadBytes)) {
            report.statusMessage = "Failed to atomically write " + item.relativeTargetPath.string();
            return report;
        }
        ++report.filesRepaired;
        report.bytesWritten += item.payloadBytes.size();
    }

    report.success = true;
    report.statusMessage = "All mod & collision files verified.";
    return report;
}

} // namespace chornobyl::launcher
