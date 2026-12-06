# ADR-0001: Stateless Control Plane and Ephemeral Game Servers

- **Status**: Proposed (Phase 0)
- **Date**: 2026-12-06

## Context

Currently, `server/` builds a single Rust binary (`deadzone-server`) that runs both:
1. The HTTP/WebSocket control plane (`api.rs`, `matchmaker.rs`, `orchestrator.rs`, `chat.rs`, `moderation.rs`) backed by local SQLite (`deadzone_cluster.db`) and in-memory `Arc<Mutex<...>>` structures (`Matchmaker::tickets`, `ClusterOrchestrator::active_instances`, `ChatHub::channels`).
2. The 60 Hz authoritative UDP game simulation (`lobby.rs`) holding live player transforms, spatial grid, lag-compensation history, and combat state in memory.

This coupling prevents horizontal scaling of the control plane, loses matchmaking state on pod restarts, and mixes long-lived API traffic with latency-sensitive 60 Hz UDP simulation.

## Decision

We split the runtime responsibilities into two deployment roles (while preserving a single-binary / `docker-compose` standalone mode for community hosts):

1. **Stateless Control Plane (`deadzone-master`)**:
   - Horizontally scalable (`>= 2` replicas behind a Kubernetes `Service`), zero in-process session/queue/cluster state.
   - **Storage Trait (`ControlPlaneStore`)**: Abstracted behind an explicit Rust trait with dedicated **PostgreSQL** and **SQLite** implementations, each with its own SQL migrations and dialect-specific queries (not `sqlx::Any`). Both backends run the same integration test suite.
   - **Postgres-only vs. Redis**: Before adding Redis as another moving part, PostgreSQL alone covers:
     - Durable accounts, loadouts, bans, reports, and idempotent match results (`match_id` primary key / `ON CONFLICT DO NOTHING`).
     - Matchmaking queue claiming via `SELECT ... FOR UPDATE SKIP LOCKED`.
     - Lightweight real-time chat/match notifications via `LISTEN/NOTIFY`.
     Redis is deferred unless `SKIP LOCKED` / `LISTEN/NOTIFY` becomes a measured bottleneck under load.
   - Any replica can serve any HTTP/WS request with no sticky sessions; killing or restarting a replica causes zero state loss.

2. **Ephemeral Stateful Game Servers (`deadzone-gameserver`)**:
   - Each pod runs **one match** (one `LobbyEngine` instance at 60 Hz) and holds all simulation state in memory.
   - We explicitly **do not** replicate 60 Hz frame state to Redis/Postgres.
   - If a game-server pod dies, that match ends. Clients detect the loss via explicit `PKT_MATCH_ABORTED` (graceful shutdown) or a bounded heartbeat/snapshot timeout (e.g., 5 seconds), then return to matchmaking.
   - Persistent match results/stats are submitted via an idempotent control-plane endpoint keyed by `match_id` so retries or crashes never double-apply rewards or corrupt data.

3. **Standalone Community Mode**:
   - Community hosts who do not use Kubernetes retain `--standalone` mode (single binary + SQLite + local UDP lobby) and a root `docker-compose.yml` (`deadzone-server` + optional Postgres/Redis) requiring no K8s/Agones.

## Consequences

- Control plane upgrades, pod kills, and autoscaling are non-disruptive.
- Game server pods remain fast (60 Hz, `<10 ms` tick time, zero external DB calls on the hot path).
- Match state is intentionally ephemeral; client UX must handle `match_aborted` / timeout gracefully by re-queuing.
