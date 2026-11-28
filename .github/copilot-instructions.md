# GitHub Copilot Instructions — Chornobyl: Recall

You are assisting on **Chornobyl: Recall**, an open-source hardcore Battle Royale mod for **S.T.A.L.K.E.R. 2: Heart of Chornobyl** (Unreal Engine `5.5.4`).

## Repository Boundaries
- `/Shared`: Header-only C++20 wire structs (`NetworkPackets.hpp`), opcodes, and quantization math. Must remain platform-agnostic (no `Windows.h`, no `enet.h`, no UE headers).
- `/Client-Mod`: Windows x64 C++20 DLL loaded by **UE4SS** into `Stalker2-Win64-Shipping.exe`. Uses **ENet** (UDP) to talk to the server.
- `/Dedicated-Server`: Cross-platform (Linux & Windows) headless C++20 authoritative server using **ENet** at 30–60Hz. Must NOT include Windows-only or UE headers.
- `/Launcher-AntiCheat`: Launcher and anti-cheat session handshake (`Timestamp + Session Hash`).

## Strict Coding Rules
1. **Zero Hallucination (UE 5.5.4 / S.T.A.L.K.E.R. 2):**
   - Never guess S.T.A.L.K.E.R. 2 class names, offsets, or UE 5.5 header paths.
   - Mark any unverified game-specific class/offset with `// TODO: [REQUIRES_DUMPER7_SDK_LOOKUP]`.
   - Prefer generic **UE4SS** `UObject` / `UFunction` reflection helpers over hardcoded SDK structs.
2. **Infrastructure First:**
   - Do not suggest snow shaders, animations, tactical slide mechanics, or gameplay polish until Milestone 1 (DLL injection -> ENet handshake -> 2-client loopback position/rotation sync) is complete.
3. **Zero Heap Allocations in Hot Loops:**
   - No `new`, `malloc`, `std::vector` resizing, or `std::string` allocations inside the server's 30–60Hz tick loop or client `ProcessEvent` hooks.
   - Use `std::array`, `std::span`, and stack buffers.
4. **Wire Format & C++20 Compliance:**
   - All `/Shared` packets must use `#pragma pack(push, 1)`, `static_assert(sizeof(...))`, and `std::memcpy` serialization.
   - Code must compile warning-free under `-std=c++20 -Wall -Wextra -Wpedantic -Werror` (GCC/Clang) and `/std:c++20 /W4 /WX` (MSVC).
