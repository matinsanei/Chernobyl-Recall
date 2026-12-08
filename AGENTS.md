# AGENTS.md — Universal AI Agent Rulebook for Chernobyl: Recall

> **Applies to:** All AI coding assistants, autonomous agents, and contributors generating code or documentation in this repository.
> **Target:** *Chernobyl: Recall* — Open-source Battle Royale mod for S.T.A.L.K.E.R. 2: Heart of Chernobyl (Unreal Engine 5.5.4).

---

## 1. Zero-Hallucination Policy (Non-Negotiable)

1. **Never invent S.T.A.L.K.E.R. 2 or UE 5.5.4 symbols:**
   - Do **NOT** guess, fabricate, or extrapolate S.T.A.L.K.E.R. 2 C++ class names, struct layouts, member offsets, vtable indices, or `GWorld`/`GNames` signatures.
   - Do **NOT** invent Unreal Engine 5.5 header paths (e.g., `#include "GameFramework/..."`) unless that exact header exists in `Client-Mod/external/CppSDK/` or `Client-Mod/external/UE4SS/`.
2. **Mandatory SDK Placeholder Tag:**
   - Whenever game-specific class names, property names, function names, or offsets are required in `/Client-Mod`, you **MUST** mark them with:
     ```cpp
     // TODO: [REQUIRES_DUMPER7_SDK_LOOKUP]
     ```
   - Use **generic UE4SS `UObject` / `UFunction` / `FProperty` reflection helpers** (e.g., `UObjectGlobals::FindFirstOf`, `ProcessEvent`, `GetValuePtrByPropertyName`) instead of hardcoded C++ SDK headers.
3. **Verify Library APIs:**
   - Only use documented **ENet** (`enet.h`), **UE4SS**, and **C++20 standard library** APIs. If an API signature is uncertain, stop and state the gap rather than guessing.

---

## 2. Infrastructure-First Mandate

We build from the network core outward. **Cosmetic and gameplay features are strictly forbidden** until **Milestone 1** (defined in `Docs/INFRASTRUCTURE_SPEC.md`) is complete and verified.

- **FORBIDDEN until Milestone 1 passes:**
  - Snow/winter shaders, material overrides, or weather/post-process effects
  - Custom animations, tactical slide/slide-cancel montages, or camera tilt
  - Vehicles, loot tables, inventory UI, weapon ballistics, or Emission visuals
  - A-Life AI stripping or story trigger removal
- **REQUIRED Milestone 1 Focus:**
  1. `Client-Mod` DLL injection via UE4SS
  2. `ENet` UDP Handshake (`C2S_Handshake` -> `S2C_HandshakeAck`)
  3. Authoritative 30–60Hz `Dedicated-Server` tick loop
  4. Basic position & rotation sync across 2 local loopback (`127.0.0.1`) clients

---

## 3. Memory & Performance Rules

1. **Zero Heap Allocations in Hot Paths:**
   - Strictly **NO** `new`, `delete`, `malloc`, `free`, `std::make_unique`, `std::make_shared`, `std::string` concatenation, or `std::vector` resizing inside:
     - `Dedicated-Server` 30Hz/60Hz tick loop
     - `Client-Mod` `ProcessEvent` hooks or per-frame `Tick` callbacks
   - Use fixed-capacity `std::array`, pre-allocated slot pools, ring buffers, and `std::span<std::byte>` stack buffers.
2. **Wire-Format Packet Discipline (`/Shared`):**
   - Every network struct **MUST** be wrapped in `#pragma pack(push, 1)` / `#pragma pack(pop)`.
   - Every network struct **MUST** have `static_assert(sizeof(StructName) == <exact_bytes>)` and satisfy `std::is_trivially_copyable_v<T> && std::is_standard_layout_v<T>`.
   - Use `std::memcpy` (never `reinterpret_cast` on unaligned wire buffers) for serialization and deserialization.

---

## 4. Monorepo Architectural Boundaries

| Directory | Allowed Contents & Responsibilities | Forbidden |
| :--- | :--- | :--- |
| `/Shared` | Header-only C++20 wire packets, opcodes, math/quantization helpers, constants | Platform headers (`Windows.h`, `enet.h`), UE4SS headers, heap allocations |
| `/Client-Mod` | UE4SS C++20 DLL, `UObject`/`UFunction` hooks, ENet client, local prediction | Authoritative game logic, server-side hit validation |
| `/Dedicated-Server` | Headless C++20 ENet server, authoritative tick loop, hit validation, zone logic | UE5/UE4SS headers, Windows-only APIs (must compile on Linux & Windows) |
| `/Launcher-AntiCheat` | Session bootstrapper, Ring-0 AC interface, `Timestamp + Session Hash` proof | Gameplay logic, direct game memory hacks |
| `/Docs` | Architecture specs, Dumper-7 workflows, milestones, and `Docs/IDEAS.md` (project ideas notebook) | Source code |

> **Ideas Notebook:** Future architectural concepts and community-requested ideas are tracked in [`Docs/IDEAS.md`](Docs/IDEAS.md). Always check it when planning new milestones or community-hosting features.

---

## 5. Code Verification Protocol

Every generated or modified C++ file **MUST**:
1. Be self-contained with explicit `#include`s (no implicit transitive header reliance).
2. Compile cleanly under **C++20** with zero warnings:
   - **GCC/Clang:** `-std=c++20 -Wall -Wextra -Wpedantic -Werror`
   - **MSVC:** `/std:c++20 /W4 /WX /permissive-`
3. Include explicit error handling:
   - Validate all incoming datagram lengths against `sizeof(PacketHeader) + header.payloadSize` before reading payloads.
   - Check every ENet initialization, host creation, and packet send return code.
   - Never ignore `[[nodiscard]]` return values.

---

## 6. Pull Request & Automated Code Review

- **Always use CodeRabbit (`@coderabbitai review`)** on every Pull Request before merging. It is free, fast, and catches edge cases across Rust, C++20, and JS.
- If CodeRabbit does not auto-trigger, post `@coderabbitai review` as a PR comment, wait for its review, address any valid findings, and verify all GitHub Actions CI checks pass before merging.
