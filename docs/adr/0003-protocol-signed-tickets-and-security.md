# ADR-0003: UDP Protocol Security, Signed Allocation Tickets, and Runtime Assets

- **Status**: Proposed (Phase 0)
- **Date**: 2026-12-06

## Context

Our 60 Hz UDP game server (`lobby.rs`) currently accepts `PKT_HANDSHAKE` with an unauthenticated `player_id` and `lobby_id`, and replies with `PKT_HANDSHAKE_ACK` (21 bytes) and subsequent `PKT_STATE_SNAPSHOT` packets (up to ~820 bytes). On the public internet, an unauthenticated UDP handshake is vulnerable to:
- **Source-IP spoofing & amplification** (a 9-byte forged packet triggering state snapshots to a victim IP).
- **Ticket / slot hijacking** (guessing `player_id` to steal another player's slot).
- **Packet floods and malformed payloads** (NaN floats, oversized datagrams).

Additionally, game-derived collision/geometry assets must never be committed to the repo or baked into container images.

## Decision

### 1. Signed Allocation Tickets (Ed25519 Asymmetric Signatures)
- `deadzone-master` signs an allocation ticket for each matched player using an **Ed25519 private key** (`TICKET_SIGNING_PRIVATE_KEY`, with `key_id` for rotation):
  `payload = { ticket_id, match_id, account_id, lobby_id, issued_at, expires_at, nonce, key_id }`
  `sig = Ed25519_Sign(private_key[key_id], canonical_payload)`
- `deadzone-gameserver` (including untrusted community-hosted servers) holds **only the Ed25519 public key(s)** (`TICKET_VERIFY_PUBLIC_KEYS`) and **cannot forge tickets**.
- Game servers validate the signature, `expires_at`, and `nonce` **entirely in memory** (zero DB calls) and enforce per-match replay protection via a `used_tickets` set (`ticket_id` + `nonce`).

### 2. Anti-Amplification Handshake Cookie / Challenge
- `PKT_HANDSHAKE_INIT` (client -> server) does **not** allocate `PlayerState` or start snapshots.
- The server replies with a tiny `PKT_CHALLENGE` containing `cookie = HMAC-SHA256(ephemeral_node_key, src_ip || src_port || time_bucket_30s)` (plus `protocol_version`).
- The client must reply with `PKT_HANDSHAKE_COMPLETE` containing the echoed `cookie` and the signed allocation ticket before joining the lobby.
- Existing per-`SocketAddr` rate limiting (`250 pkt/s`), per-IP connection/handshake limits, exact packet-length checks, and `is_finite()` validation on all floats remain enforced.

### 3. Protocol Kill Switch
- `MIN_PROTOCOL_VERSION` (env var) is checked on login and handshake; outdated clients receive an explicit `UPDATE_REQUIRED` error instead of silent deserialization failures.

### 4. Volumetric UDP DDoS Limits
- Application-level rate limiting (`250 pkt/s` per source), challenge cookies, and Kubernetes `NetworkPolicy` protect CPU and prevent amplification, **but they cannot stop volumetric UDP DDoS** that saturates the node NIC or upstream link.
- Production deployments must use provider-level DDoS scrubbing (e.g., Anycast UDP proxy / Cloudflare Spectrum / AWS Shield / ISP BGP Flowspec) in front of game-server nodes.

### 5. Runtime Geometry & Synthetic CI Assets
- No game-derived meshes, textures, or collision files are stored in git, Docker images, or CI.
- `deadzone-gameserver` reads `COLLISION_DATA_PATH` at startup; when unset or in CI, it falls back to a small synthetic AABB obstacle set.

## Consequences

- Game servers remain completely decoupled from Postgres/Redis during match joins.
- Unauthenticated spoofed UDP packets cannot trigger state snapshots or fill player slots.
- Rotating signing keys can be rolled across `deadzone-master` and `deadzone-gameserver` without dropping active players.
