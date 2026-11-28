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
   - `ChornobylServer` compiles with zero warnings on Linux/Windows (`-std=c++20 -Wall -Wextra -Wpedantic -Werror` / `/std:c++20 /W4 /WX`).
   - `ChornobylClientMod` compiles with zero warnings on Windows x64 (`ChornobylRecall.dll`).
2. **Zero-Allocation Server Loop:**
   - `Dedicated-Server` binds UDP port cleanly and executes its 60Hz tick loop with zero dynamic heap allocations inside the tick function.
3. **Two-Client Loopback Handshake (`127.0.0.1`):**
   - Two local client instances connect to `127.0.0.1`, complete `C2S_Handshake` -> `S2C_HandshakeAck` on Channel 0, and receive unique `assignedPlayerId` values (`0` and `1`).
4. **Bidirectional Transform Sync:**
   - Client A's position (`Vec3f`) and look rotation (`quantizeYaw` / `quantizePitch`) are transmitted on Channel 1, processed by `Dedicated-Server`, and received by Client B (and vice versa) at 30–60Hz.
5. **Soak & Disconnect Stability:**
   - Running 2 connected loopback clients for 5 continuous minutes results in zero crashes, zero memory growth, and clean `PlayerSlot` reclamation when either client disconnects and reconnects.
