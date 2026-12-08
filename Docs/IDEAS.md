# Project Ideas & Future Architecture Notebook

> A living notebook of architectural ideas, community-scaling concepts, and experimental features for **Chernobyl: Recall**.

---

## Idea 001: Decentralized / Federated "Torrent-Style" Clan Server Mesh

- **Status**: Concept / Backlog
- **Core Idea**:
  Distribute the server/control-plane as a **single open-source binary** (and `docker run` image) that any clan or community host can run on their own machine/VPS, automatically discovering and connecting to other community servers in a censorship-resistant, decentralized mesh — similar to how BitTorrent / Kademlia DHT cannot be shut down by taking down one central server.

### How It Works Technically
1. **Single-Binary Node (`--federated`)**:
   - Every clan runs the same lightweight binary (`Control-Plane` + `Dedicated-Server`) with zero cloud lock-in.
   - Advertises its live lobby metadata: `{ node_pubkey, ip:port, region, map_crop, current_players, max_players, tick_rate, min_protocol_version, ed25519_sig }`.
2. **Gossip / Kademlia DHT Discovery (No Single Point of Failure)**:
   - Instead of relying on one central master URL, nodes exchange signed server-list announcements over a **UDP/HTTP Gossip or Kademlia DHT** overlay seeded by community bootstrap peers (plus local `peers.json` cache).
   - If any bootstrap node goes offline, existing nodes continue discovering peers from cached peers.
3. **Asymmetric Ed25519 Identity & Web-of-Trust**:
   - Because allocation tickets and server announcements use **Ed25519 asymmetric signatures**, each clan/federation signs its own tickets and server records; no node can spoof another clan's server identity or forge tickets for another trust domain.
   - Clans can optionally subscribe to shared **signed community banlists** (opt-in moderation).

### Feasibility & Honest Trade-offs
- **Feasible?** **Yes — 100% doable.** (Similar to Quake/CS server-browser federation + Kademlia DHT + Ed25519.)
- **Key Engineering Challenges to Solve**:
  1. **Sybil / Browser Spam**: Require lightweight Proof-of-Work (hashcash) or peer-reputation rate-limiting on DHT announcements so an attacker cannot flood the browser with 100k fake servers.
  2. **NAT Traversal**: Public VPS nodes work directly over UDP `7777`; home-hosted clan servers behind NAT need UDP port-forwarding or optional STUN/hole-punching.
  3. **Global Progression / MMR**: In a decentralized mesh, MMR/inventories are local to a clan or shared within an opt-in federation (not globally authoritative across untrusted nodes).
