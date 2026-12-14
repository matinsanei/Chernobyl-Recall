# Swarm TDD & E2E Workflow Playbook

> Designed for **stateless, small-context Swarm workers** that can safely inspect and edit **1–2 files per task** without cross-session memory.

---

## 1. Golden Rules for Every Swarm Worker

1. **Strict 1–2 File Scope:** Only edit the files explicitly listed in the GitHub Issue's **Target Files** section (plus un-ignoring its single TDD test when applicable).
2. **Never Guess UE5 / S.T.A.L.K.E.R. 2 Symbols:** Follow [`AGENTS.md`](../AGENTS.md) and [`CLAUDE.md`](../CLAUDE.md) (Zero-Hallucination & Zero-Touch Game Directory).
3. **TDD Loop (RED -> GREEN -> VERIFY):**
   - **Step 1 (Branch):** `git checkout -b swarm/issue-<N>-<short-slug>`
   - **Step 2 (RED):** Run the exact failing test command from the issue (e.g., `cargo test --locked --test tdd_swarm_targets <test_name> -- --ignored`) and confirm it **FAILS**.
   - **Step 3 (IMPLEMENT):** Make the minimal, clean edit in the 1–2 target files.
   - **Step 4 (UN-IGNORE & GREEN):** Remove `#[ignore = ...]` from the target test (if in `tdd_swarm_targets.rs`) and run the full verification suite:
     - **Rust (`Control-Plane`):**
       ```bash
       cd Control-Plane
       cargo fmt --check
       cargo clippy --locked --all-targets -- -D warnings
       cargo test --locked
       ```
     - **C++20 (`Shared` / `Dedicated-Server` / `Client-Mod`):**
       ```bash
       cmake -B build -DCMAKE_BUILD_TYPE=Release
       cmake --build build --parallel
       ctest --test-dir build --output-on-failure
       ```
   - **Step 5 (PR & Review):** Open a PR targeting `main` with `Closes #<N>`, post `@coderabbitai review` if not auto-triggered, resolve any findings, wait for all CI checks to pass, and merge.

---

## 2. Test Layers in This Repository

| Layer | Location | Purpose | CI Gate |
| :--- | :--- | :--- | :--- |
| **Rust E2E Baseline** | `Control-Plane/tests/e2e_control_plane_lobby.rs` | Spawns SQLite + Axum HTTP + Ed25519 Ticket + UDP `LobbyEngine`, tests full auth -> ticket -> challenge/ack -> snapshot flow | Runs on every PR (`cargo test --locked`) |
| **Rust TDD Targets** | `Control-Plane/tests/tdd_swarm_targets.rs` | `#[ignore]` contracts for upcoming Swarm micro-issues; un-ignored as each issue lands | Opt-in via `-- --ignored` until implemented |
| **C++20 Unit & Loopback** | `Tests/Test*.cpp` (`TestUnitParity.cpp`, `TestNetcodeLoopback.cpp`, `TestZeroAlloc.cpp`, etc.) | Zero-alloc, `.chcol` BVH, ENet loopback, and `cm <-> m` quantization parity | Runs on every PR (`ctest` on Linux GCC, TSan, Windows MSVC) |

---

## 3. How to Slice Large Epics for Swarm

Never assign a multi-subsystem epic (like `#22`, `#23`, or `#24`) directly to a stateless worker. Break it down using `.github/ISSUE_TEMPLATE/swarm-task.yml` so every child issue has:
- **Max 2 target files**
- **1 concrete RED -> GREEN test command**
- **Clear Out-of-Scope guardrails**
