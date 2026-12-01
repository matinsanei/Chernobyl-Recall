# Chornobyl: Recall — Live S.T.A.L.K.E.R. 2 Switch-Over Runbook

Once **S.T.A.L.K.E.R. 2: Heart of Chornobyl** (UE `5.5.4`) is installed on your Windows machine, follow these 4 exact steps to transition from offline mock testing to live in-engine multiplayer:

---

## Step 1: Point the Launcher to Your Live Game Installation
- `ChornobylLauncher.exe` automatically scans Steam (`libraryfolders.vdf` + Registry), Xbox Game Pass (`XboxGames\S.T.A.L.K.E.R. 2- Heart of Chornobyl\Content`), and GOG Registry keys for `Stalker2-Win64-Shipping.exe`.
- To override manually during testing, run:
  ```powershell
  ChornobylLauncher.exe --mock-game-dir "D:\Games\STALKER2" --headless
  ```
- Click **VERIFY SHA-256** (or run `install_or_repair`) to atomically deploy `ChornobylRecall.dll`, `UE4SS-Settings.ini`, `Engine.ini`, and `.chcol` maps.

## Step 2: Generate Live UE 5.5.4 `CppSDK` with Dumper-7
1. Launch `Stalker2-Win64-Shipping.exe` to the main menu.
2. Inject **Dumper-7** into the process; wait for SDK generation (`C:\Dumper-7\CppSDK`).
3. Copy `CppSDK` into `Client-Mod/external/CppSDK/` and the UE4SS C++ headers into `Client-Mod/external/UE4SS/`.

## Step 3: Flip `USE_LIVE_DUMPER7_SDK=ON` and Build `ChornobylRecall.dll`
```powershell
cmake -B build-live -G "Visual Studio 17 2022" -A x64 `
  -DCHORNOBYL_BUILD_CLIENT_MOD=ON `
  -DUSE_LIVE_DUMPER7_SDK=ON
cmake --build build-live --config Release --target ChornobylClientMod
```
Copy `build-live/bin/client/Release/ChornobylRecall.dll` into `Stalker2/Binaries/Win64/Mods/ChornobylRecall/dlls/main.dll`.

## Step 4: Export Real `.chcol` Collision Maps via `CollisionDumper`
1. Load into the target Zone sector (e.g., Pripyat or Duga Radar).
2. Open the UE4SS console and run `/dump_col 2000` (exports a 2 km radius around the player).
3. Copy `%LOCALAPPDATA%\ChornobylRecall\arena.chcol` to your `Dedicated-Server` maps directory (`Pripyat.chcol` / `DugaRadar.chcol`) and restart `ChornobylServer` — the server validates the FNV-1a checksum via `validateChColBuffer()` and builds the $O(\log N)$ BVH automatically on startup.
