# Infrastructure Specification — Milestone 1 (Core Loop)

> **Status:** Authoritative Single Source of Truth for Core Infrastructure (`v0.1.0`)
> **Scope:** Covers **ONLY** the foundational networking, handshake, channel layout, and loopback sync required before any gameplay or visual features are built.

---

## 1. Scope & Explicit Non-Goals

### In Scope (Milestone 1)
- `Launcher` -> `Client-Mod` -> `Dedicated-Server` handshake & session validation.
- **ENet** UDP transport with a strict 3-channel layout.
- Headless 60Hz authoritative `Dedicated-Server` tick loop (zero heap allocations per tick).
- Bidirectional position (`Vec3f`) and look rotation (`yawQuantized`, `pitchQuantized`) sync for 2 local loopback (`127.0.0.1`) clients.

### Out of Scope (Deferred to Later Milestones)
- Snow/winter shaders, Lumen `Engine.ini` tuning, A-Life AI stripping.
- Tactical slide / slide-cancel, weapon ballistics, lag-compensated raycasting.
- Emission shrinking circles, anti-camping radiation pockets, Ring-0 driver (`ObRegisterCallbacks`) kernel implementation.

---

## 2. Handshake State Machine (`Launcher` -> `Client-Mod` -> `Dedicated-Server`)

### 2.1 State Diagram

```mermaid
stateDiagram-v2
    [*] --> LauncherInit: User launches game
    LauncherInit --> TokenReady: Compute DynamicSessionHash\n(Timestamp + Nonce + ModuleHash)
    TokenReady --> ClientConnecting: Client-Mod reads token\nENet connect (Channel 0)
    ClientConnecting --> HandshakeSent: Send C2S_HandshakePacket
    HandshakeSent --> Connected: Recv S2C_HandshakeAckPacket\n(status == Accepted)
    HandshakeSent --> Rejected: Recv S2C_HandshakeAckPacket\n(status != Accepted)
    HandshakeSent --> TimedOut: No Ack within 5000ms
    Connected --> Disconnected: S2C_Disconnect / ENet Timeout
    Rejected --> [*]
    TimedOut --> [*]
    Disconnected --> [*]
```

### 2.2 Step-by-Step Handshake Flow

1. **Launcher Session Proof Generation (`Launcher`):**
   - Generates a cryptographically random `uint64_t sessionNonce`.
   - Captures `uint64_t timestampUtcMs` (UTC epoch milliseconds).
   - Computes `dynamicSessionHash` (32-byte SHA-256/HMAC digest over `timestampUtcMs || sessionNonce || moduleBuildHash`).
   - Passes `{timestampUtcMs, sessionNonce, dynamicSessionHash, playerCallsign}` to `Client-Mod` at launch (via IPC/environment/shared memory).
   - *Milestone 1 Loopback Note:* For local `127.0.0.1` testing without the Launcher, `Client-Mod` may use a deterministic dev-mode token flagged by `clientBuildId == 0` when the server is started with `--dev-loopback`.

2. **Client Connection & Handshake (`Client-Mod` -> `Dedicated-Server` on Channel 0):**
   - `Client-Mod` calls `enet_host_connect(clientHost, &serverAddr, 3, 0)` (allocating 3 channels: `0, 1, 2`).
   - On `ENET_EVENT_TYPE_CONNECT`, `Client-Mod` sends `C2S_HandshakePacket` (`PacketOpcode::C2S_Handshake`) reliably on **Channel 0**.

3. **Server Validation (`Dedicated-Server`):**
   - Validates `PacketHeader::magic == kProtocolMagic` (`0x4352`) and `version == kProtocolVersion`.
   - Checks `timestampUtcMs` is within an acceptable replay window (e.g., `±30,000 ms` of server UTC time; bypassed only under `--dev-loopback`).
   - Verifies `dynamicSessionHash` matches the expected session proof.
   - Checks lobby capacity (`activePlayers < kMaxLobbyPlayers`, i.e., `100`).
   - On success, allocates a `PlayerSlot`, assigns `assignedPlayerId` (`0..99`), generates `sessionSalt`, and sends `S2C_HandshakeAckPacket` (`HandshakeStatus::Accepted`) reliably on **Channel 0**.
   - On failure, sends `S2C_HandshakeAckPacket` with the appropriate `HandshakeStatus` (`RejectedVersion`, `RejectedAntiCheat`, `RejectedServerFull`, `RejectedTimeout`) and disconnects the peer.

4. **Keepalive & Disconnect:**
   - Peers exchange `C2S_Heartbeat` / `S2C_HeartbeatAck` on **Channel 0** if idle, or rely on ENet's built-in peer timeout (`5000 ms`) to reclaim disconnected `PlayerSlot`s cleanly.

---

## 3. UDP Channel Layout (ENet)

Every ENet host (`Dedicated-Server` and `Client-Mod`) MUST be initialized with **`channelCount = 3`**.

| Channel ID | Delivery Guarantee | ENet Flag | Packet Opcodes | Purpose |
| :---: | :--- | :--- | :--- | :--- |
| **0** | Reliable, Ordered | `ENET_PACKET_FLAG_RELIABLE` | `C2S_Handshake`, `S2C_HandshakeAck`, `S2C_Disconnect`, `C2S_Heartbeat`, `S2C_HeartbeatAck` | Session control, authentication, and connection lifecycle |
| **1** | Unreliable, Sequenced | `0` (Default ENet sequenced) | `C2S_PlayerInput`, `S2C_PlayerState`, `S2C_WorldSnapshot` | High-frequency (30–60Hz) player transforms, velocities, and look angles; stale packets are dropped |
| **2** | Reliable, Ordered | `ENET_PACKET_FLAG_RELIABLE` | `C2S_WeaponFire`, `S2C_HitConfirm`, `S2C_PlayerEliminated`, `S2C_EmissionZone`, `S2C_AntiCampEvent` | Critical gameplay events, hit confirmations, and zone state transitions |

*Note: All packets use `Shared/NetworkPackets.hpp` (`PacketHeader` + `#pragma pack(1)` payload) and must not exceed `kMaxPacketBytes` (`1200` bytes) to prevent IP fragmentation.*

---

## 4. Authoritative Tick Loop & Zero-Allocation Contract

- **Server Tick Rate:** `60 Hz` (`16.666 ms` fixed timestep; configurable down to `30 Hz`).
- **Pre-Allocated State:**
  - `std::array<PlayerSlot, kMaxLobbyPlayers>` allocated once at startup.
  - Reusable stack-allocated `std::array<std::byte, kMaxPacketBytes>` TX/RX scratch buffers.
- **Per-Tick Execution Order:**
  1. Drain ENet events (`enet_host_service(server, &event, 0)`) until queue is empty.
  2. Validate headers (`parseHeader`) and dispatch by `PacketOpcode` into fixed `PlayerSlot` state.
  3. Step simulation / validate movement bounds.
  4. Broadcast `S2C_PlayerStatePacket` updates on **Channel 1** to connected peers.
  5. Sleep for remainder of tick budget.

---

## 5. Milestone 1 (MVP Infrastructure) — Definition of Done

Milestone 1 is **ONLY** considered complete when all 5 criteria below are verified:

1. **Clean Compilation:**
   - `ChernobylServer` compiles with zero warnings on Linux/Windows (`-std=c++20 -Wall -Wextra -Wpedantic -Werror` / `/std:c++20 /W4 /WX`).
   - `ChernobylClientMod` compiles with zero warnings on Windows x64 (`ChernobylRecall.dll`).
2. **Zero-Allocation Server Loop:**
   - `Dedicated-Server` binds UDP port cleanly and executes its 60Hz tick loop with zero dynamic heap allocations inside the tick function.
3. **Two-Client Loopback Handshake (`127.0.0.1`):**
   - Two local client instances connect to `127.0.0.1`, complete `C2S_Handshake` -> `S2C_HandshakeAck` on Channel 0, and receive unique `assignedPlayerId` values (`0` and `1`).
4. **Bidirectional Transform Sync:**
   - Client A's position (`Vec3f`) and look rotation (`quantizeYaw` / `quantizePitch`) are transmitted on Channel 1, processed by `Dedicated-Server`, and received by Client B (and vice versa) at 30–60Hz.
5. **Soak & Disconnect Stability:**
   - Running 2 connected loopback clients for 5 continuous minutes results in zero crashes, zero memory growth, and clean `PlayerSlot` reclamation when either client disconnects and reconnects.

---

## 6. Netcode QoS 2.0 (Protocol v3)

> Implemented in `Shared/NetcodeQos.hpp`, `Shared/NetworkPackets.hpp`, `Dedicated-Server`, and `Client-Mod`.
> Test coverage: `Tests/TestNetworkQos.cpp` (primitives + wire format) and `Tests/TestNetcodeLoopback.cpp` (two-client end-to-end).

### 6.1 Batched, Interest-Tiered Snapshot Replication

The server no longer emits one `S2C_PlayerState` datagram per player per tick (O(players²) packets + a 20-byte header each). Instead it ships **one `S2C_PlayerStateBatch` per observer per tick**:

- `PacketHeader` (20 B) + `S2C_PlayerStateBatchHeader` (16 B) + N × `S2C_PlayerStatePacket` (36 B), N ≤ `kSnapshotBatchMaxEntries` (24).
- Worst-case datagram is `916 B`, safely under `kMaxPacketBytes` (1200 B) — no IP fragmentation.
- Entries are selected by a **priority accumulator** (`Shared/NetcodeQos.hpp`):
  | Tier | Distance | Gain | Effective update rate @60Hz |
  | :--- | :--- | :--- | :--- |
  | Near | ≤ 25 m | 120/s | every tick (60 Hz) |
  | Mid  | ≤ 150 m | 20/s | ~20 Hz |
  | Far  | ≤ 2 km | 5/s | ~5 Hz |
  | Culled | > 2 km | 0 | not replicated |
- Self state is always replicated; a player damaged/killed within the last 2 ticks is force-replicated **only within 150 m** of the observer and is **capped at half the batch**, so an emission damage storm can never starve nearby undamaged players. A just-shipped entry resets its priority; near-tier gain refills past the threshold in one tick, so uncontended targets still update every tick while contention rotates fairly. `TestNetworkQos` asserts both.
- A per-observer byte budget (`maxSnapshotBytesPerTick`, default 1000 B) caps top-priority entries, guaranteeing bounded egress under load.

### 6.2 Connection Quality: Ping/Pong, Acks & NetStats

| Packet | Direction | Channel | Cadence | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `C2S_NetworkPing` | Client → Server | 0 (unreliable) | 1 Hz | Client timestamp probe |
| `S2C_NetworkPong` | Server → Client | 0 (unreliable) | echo | RTT sample + last acked snapshot |
| `C2S_ClientAck` | Client → Server | 1 (unreliable) | ≤10 Hz | Snapshot ack + client RTT/jitter/loss |
| `S2C_NetStats` | Server → Client | 0 (unreliable) | 2 s | Authoritative RTT/jitter/loss, tick health, player counts, egress |

- Server-side quality uses ENet's own `roundTripTime`, `packetLoss`, and the `RttEstimator` (RFC 6298-style SRTT + mean deviation; jitter starts at zero rather than RTT/2 so the first pong cannot yank the render buffer backward).
- Client uses the same estimator to drive an **adaptive interpolation delay**: `clamp(50 ms + 2 × jitter, 40 ms, 200 ms)`, with **slewed** per-frame (±2 ms) and per-entity (±4 ms/snapshot) adjustments. Each proxy also widens its window to cover two observed replication intervals, so 5–20 Hz far entities interpolate instead of snapping.
- Snapshot acks advance `PlayerSlot::lastAckedSnapshotSeq`, the baseline used for reconciliation and future delta compression; the client only acks a batch when all of its entries were enqueued successfully.

### 6.3 Anti-Abuse & Flood Protection

- **Pre-auth staging (`PendingAuthSlot`, 128 entries):** a `C2S_Hello` allocates a staged challenge, *not* a `PlayerSlot`. Unauthenticated peers can never exhaust the 100-slot lobby. Challenges expire after `pendingAuthTimeoutMs` (5 s) and are cleared on `ENET_EVENT_TYPE_DISCONNECT` so recycled peer pointers cannot inherit stale nonces.
- **Layered handshake budgets:** payload parsing/version validation happen first; then the **per-peer** control bucket (8/s burst 16); only then the **global CPU backstop** (1000/s burst 2000, sized above the theoretical 100-peer × 8/s ceiling). Global exhaustion answers `S2C_HandshakeAck(RejectedRateLimited)` on the open connection instead of silently dropping. Data-plane packets from unauthenticated peers are simply dropped.
- **Idle-socket reaping:** staged challenges expire after 5 s and the peer's ENet connection is closed; a hard 15 s staging lifetime cannot be extended by trickling Hello retries. Unauthenticated sockets therefore cannot hold the host's 100 peer slots indefinitely.
- **Client handshake resilience:** the client re-sends `C2S_Hello` (reliable) while unauthenticated, but pauses retries for 3 s after receiving a challenge so an in-flight challenge/response is never superseded; it never sends inputs/interacts before it has an assigned id.
- **Dev-key containment:** the public `Chernobyl_Local_Dev_Loopback_Key` fallback is honoured **only for genuine loopback peers** on both the game server and the master server. Remote authentication/registration requires `CHERNOBYL_SERVER_KEY`.
- **Per-peer datagram budget** (240/s burst 480) drops floods before any parsing/validation work.
- **Per-peer challenge throttle** (8/s burst 16) and a 3-strike failure limit on `C2S_AuthResponse`.
- **Anti-replay sequence window** (64-entry bitmap, wrap-safe RFC 1982 serial arithmetic) rejects duplicated/stale `C2S_WeaponFire.shotSequence` values, including across 32-bit wraparound.
- **Legacy `C2S_Handshake`** (no 3-way challenge) is accepted **only from genuine loopback peers** (`127.0.0.1`/`::1`) with `allowDevLoopback` on. It refuses to re-authenticate an existing/kicked slot, shares the global handshake budget, and can be disabled entirely with `--no-dev-loopback`. Production nodes should run with that flag.
- **Speed-hack handling:** over-speed inputs are accepted only as a position clamped to the maximum legal step (an honest snap recovers; a teleporter gains no speed), violations are counted at most once per 250 ms and decay after 2 s, and >8 counted violations send `S2C_Disconnect(AntiCheatKick)`. The client exits its network loop on `S2C_Disconnect`/ENet DISCONNECT instead of spinning on a dead peer.
- **Client input cadence:** local input is capped at ~60 Hz (matching the server tick) rather than one datagram per render frame, so a 240+ FPS client cannot exhaust its own per-peer budget.

### 6.4 Master Server Hardening

- `ServerRegisterReqPacket` now carries `registrationNonce`, `timestampUtcMs` and a 32-byte **HMAC-SHA256** proof over every copied field: `serverName | port | zone | maxPlayers | currentPlayers | matchState | avgTickMs | nonce | timestamp`, verified with a 60 s freshness window. The raw 32-byte name is signed byte-for-byte (full-length names work); all log conversions are precision-bounded (`%.32s`/`%.24s`) so attacker-controlled strings cannot cause OOB reads.
- **Replay guards:** the master keeps a bounded cache of recently accepted registration nonces and rejects any replay from **any** source address within the window; re-registration must also present a strictly newer timestamp than the endpoint's last accepted one. The public dev key is accepted from loopback only.
- Heartbeats are **peer-bound**: only the ENet connection that registered a `serverId` may update it. Pruned/disconnected records drop their peer pointer immediately, so a recycled `ENetPeer*` can never re-activate a stale listing.
- Re-registration preserves a **stable `serverId`** for the same `ip:port` (including after pruning); a different endpoint claiming a freed slot always receives a fresh ID.
- Matchmaking is **load-aware**: score = fill-ratio × 2 + heartbeat freshness − tick-time penalty. The preferred zone is a hard filter, not a score bonus.
- Per-peer token buckets rate-limit registration (cost 4), matchmaking (cost 1), and heartbeats (cost 0.5); disconnect cleans the bucket and immediately deactivates bound servers.
- **Liveness:** the game server retries registration every 3 s while unregistered, and a `ServerHeartbeatResponse(acknowledged=0)` immediately triggers a fresh signed re-registration.

### 6.5 Updated Channel Layout

| Channel | Delivery | New Opcodes |
| :---: | :--- | :--- |
| **0** | Reliable / unordered-tel | `C2S_NetworkPing`, `S2C_NetworkPong`, `S2C_NetStats`, `S2C_Disconnect` |
| **1** | Unreliable sequenced | `S2C_PlayerStateBatch`, `C2S_ClientAck` |
| **2** | Reliable ordered | unchanged combat/loot/zone events |

### 6.6 Verification

```bash
ctest --test-dir build --output-on-failure
./build/bin/server/ChernobylTestBot --wall-test
./build/bin/server/ChernobylTestBot --benchmark-ticks 600 --bots 100
```

Passing criteria: `TestNetworkQos` (window/bucket/RTT/priority/batch/HMAC), `TestNetcodeLoopback` (2-client auth → batched sync → ack → pong → flood-drop), and the 100-bot p99 tick budget (< 16.6 ms).
