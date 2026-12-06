# ADR-0002: Agones for Game Server Fleets, UDP Port Strategy, and Graceful Shutdown

- **Status**: Proposed (Phase 0)
- **Date**: 2026-12-06

## Context

Authoritative 60 Hz UDP game servers cannot sit behind standard HTTP/TCP Kubernetes `Ingress` or `ClusterIP` Services without proxy overhead, and creating one `LoadBalancer` per pod is prohibitively expensive and slow. We need:
- Direct `IP:port` UDP reachability from clients to the allocated game-server pod.
- Safe fleet scaling and rolling updates that do not kill active matches while rotating idle servers.
- Health checking and graceful shutdown integrated with Kubernetes pod lifecycle.

## Decision

### 1. Agones (Optional K8s Target) vs. Minimal Custom Controller
We choose **Agones** (`Fleet`, `GameServer`, `GameServerAllocation`) as the **optional Kubernetes** game-server orchestrator. The default deployment path remains a **single binary / plain `docker run` / `docker-compose.yml`** with zero Kubernetes or Agones dependency.

- **Justification**: A minimal custom controller would have to reimplement collision-free `hostPort` allocation, a `Ready -> Allocated -> Shutdown` lifecycle state machine, sidecar SDK health checks, and safe rolling updates. Agones provides these out of the box.

### 2. Multi-Match Packing: 1 Pod = 1 Match vs. N Matches per Pod
- Our 60 Hz benchmarks show a 300-player lobby uses `~0.48` cores, meaning a small 10-player match uses `<0.02` cores. Running `1 pod = 1 match` for small matches wastes Kubernetes scheduling overhead and Agones sidecar memory.
- **Decision**: Support **N matches per game-server pod** (`MAX_LOBBIES_PER_POD`, configurable; `1` for 300-player mega-lobbies, `4-10` for 10-60 player matches).
- **Agones Packing**: When available in the target Agones release (Agones `>= 1.41` Counters/Lists), use a `matches` Counter (`capacity = MAX_LOBBIES_PER_POD`) so `GameServerAllocation` can pack multiple matches onto one pod and decrement on match end before returning to `Ready`. (If Counters/Lists are disabled/unavailable, fall back to `1 pod = 1 match`.)
- **Trade-offs**:
  - *Pros*: 4–10x better CPU/RAM bin-packing and fewer pod allocations.
  - *Cons*: Shared-fate blast radius (1 pod crash aborts `N` matches instead of `1`) and potential noisy-neighbor jitter if matches spike simultaneously.

### 2. UDP Port Strategy & Client Discovery
- **Port Strategy**: Agones `Dynamic` port policy mapping container port `7777/udp` to a node `hostPort` range (e.g., `7000-8000/udp`). No per-pod `LoadBalancer`.
- **Discovery Flow**:
  1. Clients queue via `POST /api/matchmaking/queue` on `deadzone-master`.
  2. When a match is formed, `deadzone-master` calls the Agones Allocation API (`GameServerAllocation`) selecting `Ready` pods in the target region.
  3. Agones marks a pod `Allocated` and returns `status.address` + `status.ports[0].port`.
  4. `deadzone-master` stores `{ match_id, host, port }` in Redis and returns it (plus a signed allocation ticket) to matched clients polling `GET /api/matchmaking/status` (or via WebSocket).
  5. Clients connect directly via UDP to `host:port`.

### 3. Graceful Shutdown Semantics
- On `SIGTERM` (pod eviction, rolling update, or manual delete):
  1. `deadzone-gameserver` sets `draining = true` and stops accepting new `PKT_HANDSHAKE` joins.
  2. Sends `PKT_MATCH_ABORTED` (with reason `SERVER_SHUTDOWN`) to all connected clients.
  3. Flushes any pending idempotent match summary/telemetry to the control plane (if configured) and logs final metrics.
  4. Calls Agones SDK `Shutdown()` (when `AGONES_SDK_HTTP_PORT` is set) and exits cleanly within `SHUTDOWN_GRACE_SECS` (default `10s`, below K8s `terminationGracePeriodSeconds: 15`).
- During rolling updates, Agones rotates `Ready` pods immediately while `Allocated` pods finish their match (or hit a configurable max match TTL).

## Consequences

- Clusters must install Agones CRDs/controller (automated in CI `e2e-chaos.yml` and documented for local `kind`/`k3s`).
- Nodes hosting game servers must allow inbound UDP on the configured `hostPort` range (`7000-8000/udp`).
- In-cluster chaos load generators can target the allocated `GameServer` `address:port` directly without `kind` host-port mapping issues.
