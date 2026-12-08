<p align="center">
  <img src="Launcher-AntiCheat/Launcher/ui/assets/wallpaper.jpg" alt="Chernobyl: Recall — Hardcore Snowy Battle Royale" width="100%" />
</p>

<p align="center">
  <img src="Launcher-AntiCheat/Launcher/ui/assets/logo.png" alt="Chernobyl: Recall Logo" width="120" />
</p>

<h1 align="center">Chernobyl: Recall</h1>

**Chernobyl: Recall** is an open-source, hardcore, snowy Battle Royale modification built on top of **S.T.A.L.K.E.R. 2: Heart of Chernobyl** (Unreal Engine 5.5.4).

> **Status:** Foundational Architecture & Networking Scaffold (`v0.1.0`)

---

## Vision & Core Pillars

- **100-Player Hardcore Zone BR:** Fast-paced, high-stakes firefights across cropped iconic regions of the Zone (Pripyat, Duga, Red Forest) enveloped in a custom snowy winter overhaul.
- **Tactical Movement (Slide & Slide Cancel):** Responsive, skill-expressive locomotion hooking `UCharacterMovementComponent` with stamina-linked tactical slides, procedural camera tilt, and instant slide-cancels.
- **Dynamic Emission Circles:** Server-authoritative shrinking Emission walls that escalate radiation DPS and trigger atmospheric surges.
- **Anti-Camping Countermeasures:** Server-side stationary tracking spawns localized radiation pockets, anomaly surges, or PDA radio pings to keep matches moving.
- **Competitive Performance:** Strips heavy single-player `A-Life` AI, story triggers, and redundant Lumen passes to target high, stable framerates on mid-range GPUs (e.g., RTX 4060).

---

## High-Level Architecture

```
+-----------------------------------+        UDP (30-60Hz)        +-----------------------------------+
|      S.T.A.L.K.E.R. 2 Client      | <=========================> |     Authoritative C++20 Server    |
|  (Stalker2-Win64-Shipping.exe)    |   Zero-Copy Binary Packets  |     (Dedicated-Server / ENet)     |
|                                   |   (/Shared/NetworkPackets)  |                                   |
|  +-----------------------------+  |                             |  - 100-Player Lobby & Tick Loop   |
|  |   UE4SS C++ Client-Mod DLL  |  |                             |  - Lag-Compensated Hit Validation |
|  |  - A-Life & Trigger Strip   |  |                             |  - Emission Zone & Map Cropping   |
|  |  - Tactical Slide / Cancel  |  |                             |  - Anti-Camping Radiation Pockets |
|  |  - Remote Player Sync       |  |                             +-----------------------------------+
|  +-----------------------------+  |                                               ^
|  +-----------------------------+  |                                               |
|  |  Launcher & Ring-0 AC       |  |---- Dynamic Session Hash + Timestamp Proof ---+
|  +-----------------------------+  |
+-----------------------------------+
```

---

## Netcode QoS (Protocol v3)

Competitive-grade transport on top of ENet UDP:

- **Batched, interest-tiered snapshots** — one datagram per observer per tick, packed with up to 24 player states; update rate scales by distance (60 Hz near, ~20 Hz mid, ~5 Hz far, culled past 2 km) via per-observer priority accumulators.
- **Per-client bandwidth budgets** and **per-peer token-bucket rate limiting** to keep 100-player egress bounded and absorb packet floods.
- **RTT / jitter / loss telemetry** — 1 Hz ping-pong, snapshot acks, 2 s `S2C_NetStats`, and client-side **adaptive interpolation delay** driven by measured jitter.
- **Anti-abuse by construction** — 3-way HMAC challenge/response with pre-auth staging (unauthenticated peers cannot exhaust lobby slots), 64-entry anti-replay windows, speed-hack auto-kick, and HMAC-secured server registration against the Master Server.
- **Load-aware matchmaking** — fill ratio + heartbeat freshness + tick health + preferred-zone scoring, with peer-bound heartbeats and stable server IDs.

Full specification: [`Docs/INFRASTRUCTURE_SPEC.md` §6](Docs/INFRASTRUCTURE_SPEC.md).

---

## Repository Structure

| Directory | Purpose |
| :--- | :--- |
| `/Client-Mod` | C++20 UE4SS mod DLL injected into `Stalker2-Win64-Shipping.exe` |
| `/Dedicated-Server` | Headless C++20 authoritative UDP game server (30–60Hz tickrate, BVH raycaster, 60-tick Lag Compensation) |
| `/Master-Server` | Multi-lobby Master Server & Matchmaker coordinating 10+ concurrent 100-player game servers |
| `/Launcher-AntiCheat` | Custom launcher + kernel-level anti-cheat (`ObRegisterCallbacks`, ephemeral session keys) |
| `/Shared` | Header-only zero-allocation binary UDP packets, 3-way challenge-response auth, `.chcol` collision format |
| `/Docs` | Architecture diagrams, Dumper-7 SDK dumping workflow, and MVP roadmap |

---

## Contributor Environment Setup

### 1. Prerequisites
- **Game:** S.T.A.L.K.E.R. 2: Heart of Chernobyl (UE `5.5.4`, `Stalker2-Win64-Shipping.exe`)
- **Toolchain:**
  - Windows (Client-Mod + Server): Visual Studio 2022 (MSVC v143, C++20) & CMake `3.24+`
  - Linux (Dedicated-Server only): GCC `13+` or Clang `17+` & CMake `3.24+`
- **Reverse Engineering Tools:**
  - [UE4SS](https://github.com/UE4SS-RE/RE-UE4SS) (Experimental / UE 5.5 compatible build)
  - [Dumper-7](https://github.com/Encryqed/Dumper-7) (for generating `CppSDK` offsets/headers)

### 2. Dumping the UE 5.5.4 SDK with Dumper-7
1. Launch `Stalker2-Win64-Shipping.exe` to the main menu.
2. Inject **Dumper-7** DLL using your preferred injector.
3. Wait for `CppSDK` generation to finish (output defaults to `C:\Dumper-7\`).
4. Copy the generated `CppSDK` folder into:
   ```text
   Client-Mod/external/CppSDK/
   ```
5. Place the UE4SS C++ Modding SDK headers into:
   ```text
   Client-Mod/external/UE4SS/
   ```

### 3. Building with CMake

**Dedicated Server & Master Server (Linux or Windows):**
```bash
cmake -B build -DCMAKE_BUILD_TYPE=Release -DCHERNOBYL_BUILD_SERVER=ON -DCHERNOBYL_BUILD_MASTER_SERVER=ON -DCHERNOBYL_BUILD_CLIENT_MOD=OFF
cmake --build build --config Release -j
./build/bin/master/ChernobylMasterServer --port 17770
./build/bin/server/ChernobylServer --port 7777 --tickrate 60 --master-host 127.0.0.1:17770
```

**Containerized Node Deployment (Docker):**
```bash
docker build -t chernobyl-recall-node .
# Run Master Server:
docker run -d -p 17770:17770/udp -e CHERNOBYL_SERVER_KEY="your-secret" chernobyl-recall-node ChernobylMasterServer --port 17770
# Run Dedicated Game Server Node:
docker run -d -p 7777:7777/udp -e CHERNOBYL_SERVER_KEY="your-secret" chernobyl-recall-node ChernobylServer --port 7777 --tickrate 60 --master-host <master-ip>:17770
```

**Client Mod + Dedicated Server (Windows x64):**
```powershell
cmake -B build -G "Visual Studio 17 2022" -A x64 -DCHERNOBYL_FETCH_ENET=ON
cmake --build build --config Release
```
Copy `build/bin/client/Release/ChernobylRecall.dll` into your UE4SS mods folder:
`Stalker2/Binaries/Win64/Mods/ChernobylRecall/dlls/main.dll` and register it in `mods.txt`.

### 4. Performance `Engine.ini` Overrides
For competitive 100-player framerates on mid-range GPUs (e.g., RTX 4060), deploy the provided `Client-Mod/config/Engine.ini` overrides to disable heavy single-player Lumen GI/Reflections and tune shadow cascades while preserving winter atmospheric fog.

---

## Contributing
Pull requests are welcome! Please ensure all C++20 code compiles cleanly with `/W4 /WX` (MSVC) or `-Wall -Wextra -Wpedantic -Werror` (GCC/Clang) and avoids heap allocations in hot networking loops.

---

## Unified Control Plane & Cloud-Native Infrastructure (`Control-Plane/`)

Alongside the C++20 UE4SS `Client-Mod`, `Launcher-AntiCheat`, and `Dedicated-Server`, this repository includes a **Rust Stateless Control Plane & 60 Hz UDP Lobby Engine** (`Control-Plane/`) with Kubernetes/Agones support:

### 1. Community Host Quickstart (Standalone / Plain Docker)
```bash
# Single binary (SQLite WAL + 60 Hz UDP lobby)
cd Control-Plane && cargo run --release --bin deadzone-server

# Or plain Docker Compose (non-root distroless, read-only rootfs)
docker compose up -d
```

### 2. Kubernetes Install (Stateless Control Plane + Agones)
```bash
kubectl create secret generic deadzone-secrets \
  --from-literal=DATABASE_URL="postgres://user:pass@postgres:5432/deadzone" \
  --from-literal=TICKET_SIGNING_PRIVATE_KEY="<base64-ed25519-private-32B>" \
  --from-literal=TICKET_VERIFY_PUBLIC_KEYS="k1:<base64-ed25519-public-32B>"

helm install deadzone deploy/helm/deadzone \
  -f deploy/helm/deadzone/values-prod-multinode.yaml \
  --set secrets.existingSecret=deadzone-secrets
```
- **Rollback**: `helm rollback deadzone <revision>`
- **Protocol Kill Switch**: bump `MIN_PROTOCOL_VERSION` (`protocol.minVersion`) to return `426 UPDATE_REQUIRED` / `PKT_UPDATE_REQUIRED` to outdated clients.

### 3. Local Chaos Suite (`kind` + Agones)
```bash
kind create cluster --config deploy/k8s/kind-config.yaml
docker build -t deadzone-server:ci ./Control-Plane && kind load docker-image deadzone-server:ci
helm repo add agones https://agones.dev/chart/stable && helm install agones agones/agones -n agones-system --create-namespace --wait
./scripts/chaos_suite.sh
```

### 4. Unified Architecture & UDP Threat Model
- **Control Plane (`Control-Plane/`)**: Stateless HTTP/WS (`>=2` replicas), PostgreSQL (`FOR UPDATE SKIP LOCKED`) + SQLite storage trait, idempotent `/api/matches/result`, Ed25519 signed allocation tickets, `/healthz`, `/readyz`, `/metrics` (Prometheus + `deploy/grafana/deadzone-dashboard.json`).
- **UDP Hardening**: Stateless `PKT_CHALLENGE` HMAC cookie (anti-amplification), Ed25519 ticket verification (game servers hold only public keys), per-`SocketAddr` rate limiting (`250 pkt/s`), exact length & `is_finite()` checks, and `cargo-fuzz` target (`Control-Plane/fuzz/`).
- **Volumetric DDoS**: Application rate-limiting and `NetworkPolicy` cannot stop NIC-saturating UDP floods; production deployments require provider-level Anycast/scrubbing mitigation.
