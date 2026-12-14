use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::Serialize;
use sha2::Sha256;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tracing::{error, info, warn};

use crate::anticheat::AntiCheatMonitor;
use crate::tickets::{AllocationTicket, TicketVerifier};

type HmacSha256 = Hmac<Sha256>;

pub const PROTOCOL_VERSION: u16 = 1;

pub const PKT_HANDSHAKE: u8 = 0x01;
pub const PKT_TRANSFORM: u8 = 0x02;
pub const PKT_WEAPON_FIRE: u8 = 0x03;
pub const PKT_DAMAGE_EVENT: u8 = 0x04;
pub const PKT_PING: u8 = 0x05;
pub const PKT_HANDSHAKE_COMPLETE: u8 = 0x06;

pub const PKT_CHALLENGE: u8 = 0x80;
pub const PKT_HANDSHAKE_ACK: u8 = 0x81;
pub const PKT_STATE_SNAPSHOT: u8 = 0x82;
pub const PKT_PONG: u8 = 0x85;
pub const PKT_MATCH_ABORTED: u8 = 0x86;
pub const PKT_UPDATE_REQUIRED: u8 = 0x87;

const CELL_SIZE: f32 = 100.0;
const MAX_AOI_ACTORS: usize = 32;
const MAX_PKTS_PER_ADDR_PER_SEC: u32 = 250;
const LAG_COMP_HISTORY_TICKS: usize = 64;

#[derive(Clone, Debug)]
pub struct PlayerState {
    pub id: u32,
    pub addr: SocketAddr,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub hp: f32,
    pub flags: u8,
    pub last_seq: u32,
    pub last_client_ts_us: u64,
    pub last_seen: Instant,
}

#[derive(Clone, Copy, Debug)]
struct Aabb {
    min_x: f32,
    min_y: f32,
    min_z: f32,
    max_x: f32,
    max_y: f32,
    max_z: f32,
}

impl Aabb {
    fn intersect_ray(&self, origin: [f32; 3], inv_dir: [f32; 3], max_t: f32) -> Option<f32> {
        let tx1 = (self.min_x - origin[0]) * inv_dir[0];
        let tx2 = (self.max_x - origin[0]) * inv_dir[0];
        let mut tmin = tx1.min(tx2);
        let mut tmax = tx1.max(tx2);

        let ty1 = (self.min_y - origin[1]) * inv_dir[1];
        let ty2 = (self.max_y - origin[1]) * inv_dir[1];
        tmin = tmin.max(ty1.min(ty2));
        tmax = tmax.min(ty1.max(ty2));

        let tz1 = (self.min_z - origin[2]) * inv_dir[2];
        let tz2 = (self.max_z - origin[2]) * inv_dir[2];
        tmin = tmin.max(tz1.min(tz2));
        tmax = tmax.min(tz1.max(tz2));

        if tmax >= tmin.max(0.0) && tmin <= max_t {
            Some(tmin.max(0.0))
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LobbyTelemetry {
    pub lobby_id: u32,
    pub active_players: usize,
    pub max_players: usize,
    pub tick_rate_hz: u32,
    pub tick_budget_us: u64,
    pub total_ticks: u64,
    pub last_tick_us: u64,
    pub avg_tick_us: f64,
    pub p50_tick_us: u64,
    pub p95_tick_us: u64,
    pub p99_tick_us: u64,
    pub max_tick_us: u64,
    pub tick_overruns: u64,
    pub packets_in_total: u64,
    pub packets_out_total: u64,
    pub bytes_in_total: u64,
    pub bytes_out_total: u64,
    pub shots_fired_total: u64,
    pub hits_total: u64,
    pub dropped_malformed: u64,
    pub dropped_ratelimit: u64,
    pub anticheat_violations: u64,
    pub emission_radius: f32,
}

struct PendingDamage {
    attacker_id: u32,
    target_id: u32,
    bone_id: u8,
    damage: f32,
    remaining_hp: f32,
}

struct RateEntry {
    window_start: Instant,
    count: u32,
}

struct LagCompFrame {
    entries: Vec<(u32, (f32, f32, f32))>,
}

impl LagCompFrame {
    fn with_capacity(max_players: usize) -> Self {
        Self {
            entries: Vec::with_capacity(max_players),
        }
    }

    fn lookup(&self, player_id: u32) -> Option<(f32, f32, f32)> {
        self.entries
            .binary_search_by_key(&player_id, |&(id, _)| id)
            .ok()
            .map(|idx| self.entries[idx].1)
    }
}

struct LagCompRingBuffer {
    frames: Vec<LagCompFrame>,
    head: usize,
    len: usize,
}

impl LagCompRingBuffer {
    fn new(max_players: usize) -> Self {
        let mut frames = Vec::with_capacity(LAG_COMP_HISTORY_TICKS);
        for _ in 0..LAG_COMP_HISTORY_TICKS {
            frames.push(LagCompFrame::with_capacity(max_players));
        }
        Self {
            frames,
            head: 0,
            len: 0,
        }
    }

    fn push_frame<'a, I>(&mut self, players: I)
    where
        I: Iterator<Item = &'a PlayerState>,
    {
        let next_idx = if self.len == 0 {
            0
        } else {
            (self.head + 1) % LAG_COMP_HISTORY_TICKS
        };
        let frame = &mut self.frames[next_idx];
        frame.entries.clear();
        for p in players {
            frame.entries.push((p.id, (p.x, p.y, p.z)));
        }
        frame.entries.sort_unstable_by_key(|&(id, _)| id);
        self.head = next_idx;
        if self.len < LAG_COMP_HISTORY_TICKS {
            self.len += 1;
        }
    }

    fn rewind_frame(&self, ticks_back: usize) -> Option<&LagCompFrame> {
        if self.len <= ticks_back {
            return None;
        }
        let idx = (self.head + LAG_COMP_HISTORY_TICKS - ticks_back) % LAG_COMP_HISTORY_TICKS;
        Some(&self.frames[idx])
    }
}

type PosHistory = Arc<Mutex<LagCompRingBuffer>>;

#[derive(Clone)]
pub struct LobbyEngine {
    lobby_id: u32,
    max_players: usize,
    tick_rate_hz: u32,
    tick_budget_us: u64,
    players: Arc<Mutex<HashMap<u32, PlayerState>>>,
    history: PosHistory,
    obstacles: Arc<Vec<Aabb>>,
    rate_limits: Arc<Mutex<HashMap<SocketAddr, RateEntry>>>,
    telemetry: Arc<Mutex<LobbyTelemetry>>,
    tick_samples: Arc<Mutex<Vec<u64>>>,
    packets_in: Arc<AtomicU64>,
    packets_out: Arc<AtomicU64>,
    bytes_in: Arc<AtomicU64>,
    bytes_out: Arc<AtomicU64>,
    shots_fired: Arc<AtomicU64>,
    hits_total: Arc<AtomicU64>,
    dropped_malformed: Arc<AtomicU64>,
    dropped_ratelimit: Arc<AtomicU64>,
    anticheat_violations: Arc<AtomicU64>,
    anticheat: Arc<Mutex<AntiCheatMonitor>>,
    draining: Arc<AtomicBool>,
    challenge_secret: [u8; 32],
    min_protocol_version: u16,
    ticket_verifier: Option<TicketVerifier>,
}

impl LobbyEngine {
    pub fn new(lobby_id: u32, max_players: usize, tick_rate_hz: u32) -> Self {
        let safe_hz = tick_rate_hz.clamp(10, 120);
        let tick_budget_us = 1_000_000 / safe_hz as u64;

        // Generate 400 deterministic static AABB cover/building obstacles across the combat sector
        let mut obstacles = Vec::with_capacity(400);
        for i in 0..400 {
            let angle = (i as f32) * 2.3999632;
            let r = 30.0 + ((i as f32) * 1.7) % 600.0;
            let cx = r * angle.cos();
            let cy = r * angle.sin();
            obstacles.push(Aabb {
                min_x: cx - 3.0,
                min_y: cy - 3.0,
                min_z: 0.0,
                max_x: cx + 3.0,
                max_y: cy + 3.0,
                max_z: 12.0,
            });
        }

        Self {
            lobby_id,
            max_players,
            tick_rate_hz: safe_hz,
            tick_budget_us,
            players: Arc::new(Mutex::new(HashMap::with_capacity(max_players))),
            history: Arc::new(Mutex::new(LagCompRingBuffer::new(max_players))),
            obstacles: Arc::new(obstacles),
            rate_limits: Arc::new(Mutex::new(HashMap::with_capacity(512))),
            telemetry: Arc::new(Mutex::new(LobbyTelemetry {
                lobby_id,
                active_players: 0,
                max_players,
                tick_rate_hz: safe_hz,
                tick_budget_us,
                total_ticks: 0,
                last_tick_us: 0,
                avg_tick_us: 0.0,
                p50_tick_us: 0,
                p95_tick_us: 0,
                p99_tick_us: 0,
                max_tick_us: 0,
                tick_overruns: 0,
                packets_in_total: 0,
                packets_out_total: 0,
                bytes_in_total: 0,
                bytes_out_total: 0,
                shots_fired_total: 0,
                hits_total: 0,
                dropped_malformed: 0,
                dropped_ratelimit: 0,
                anticheat_violations: 0,
                emission_radius: 4000.0,
            })),
            tick_samples: Arc::new(Mutex::new(Vec::with_capacity(2048))),
            packets_in: Arc::new(AtomicU64::new(0)),
            packets_out: Arc::new(AtomicU64::new(0)),
            bytes_in: Arc::new(AtomicU64::new(0)),
            bytes_out: Arc::new(AtomicU64::new(0)),
            shots_fired: Arc::new(AtomicU64::new(0)),
            hits_total: Arc::new(AtomicU64::new(0)),
            dropped_malformed: Arc::new(AtomicU64::new(0)),
            dropped_ratelimit: Arc::new(AtomicU64::new(0)),
            anticheat_violations: Arc::new(AtomicU64::new(0)),
            anticheat: Arc::new(Mutex::new(AntiCheatMonitor::default())),
            draining: Arc::new(AtomicBool::new(false)),
            challenge_secret: {
                let mut key = [0u8; 32];
                rand::rngs::OsRng.fill_bytes(&mut key);
                key
            },
            min_protocol_version: PROTOCOL_VERSION,
            ticket_verifier: None,
        }
    }

    pub fn with_security(
        mut self,
        min_protocol_version: u16,
        ticket_verifier: Option<TicketVerifier>,
    ) -> Self {
        self.min_protocol_version = min_protocol_version;
        self.ticket_verifier = ticket_verifier;
        self
    }

    fn compute_cookie(&self, src_addr: SocketAddr, bucket: u32) -> [u8; 16] {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.challenge_secret)
            .expect("HMAC accepts 32-byte key");
        mac.update(src_addr.to_string().as_bytes());
        mac.update(&bucket.to_le_bytes());
        let res = mac.finalize().into_bytes();
        let mut out = [0u8; 16];
        out.copy_from_slice(&res[..16]);
        out
    }

    fn current_bucket() -> u32 {
        (SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            / 30) as u32
    }

    pub fn begin_drain(&self) {
        self.draining.store(true, Ordering::SeqCst);
    }

    pub fn get_telemetry(&self) -> LobbyTelemetry {
        let mut t = self.telemetry.lock().unwrap().clone();
        t.packets_in_total = self.packets_in.load(Ordering::Relaxed);
        t.packets_out_total = self.packets_out.load(Ordering::Relaxed);
        t.bytes_in_total = self.bytes_in.load(Ordering::Relaxed);
        t.bytes_out_total = self.bytes_out.load(Ordering::Relaxed);
        t.shots_fired_total = self.shots_fired.load(Ordering::Relaxed);
        t.hits_total = self.hits_total.load(Ordering::Relaxed);
        t.dropped_malformed = self.dropped_malformed.load(Ordering::Relaxed);
        t.dropped_ratelimit = self.dropped_ratelimit.load(Ordering::Relaxed);
        t.anticheat_violations = self.anticheat_violations.load(Ordering::Relaxed);
        t
    }

    fn check_rate_limit(&self, addr: SocketAddr) -> bool {
        let mut rl = self.rate_limits.lock().unwrap();
        let now = Instant::now();
        if rl.len() > 4096 {
            rl.retain(|_, v| now.duration_since(v.window_start) < Duration::from_secs(2));
        }
        let entry = rl.entry(addr).or_insert(RateEntry {
            window_start: now,
            count: 0,
        });
        if now.duration_since(entry.window_start) >= Duration::from_secs(1) {
            entry.window_start = now;
            entry.count = 1;
            true
        } else {
            entry.count += 1;
            entry.count <= MAX_PKTS_PER_ADDR_PER_SEC
        }
    }

    pub async fn run_udp_server(self, bind_addr: &str) -> std::io::Result<()> {
        let socket = Arc::new(UdpSocket::bind(bind_addr).await?);
        let local_addr = socket.local_addr()?;
        info!(
            "[LOBBY-{}] Authoritative UDP Game Server listening on {} (Max: {} players @ {} Hz, budget {}us)",
            self.lobby_id, local_addr, self.max_players, self.tick_rate_hz, self.tick_budget_us
        );
        self.run_udp_on_socket(socket).await
    }

    pub async fn run_udp_on_socket(self, socket: Arc<UdpSocket>) -> std::io::Result<()> {
        let rx_socket = socket.clone();
        let rx_engine = self.clone();
        let pending_damages = Arc::new(Mutex::new(Vec::<PendingDamage>::with_capacity(256)));
        let rx_damages = pending_damages.clone();

        tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            loop {
                match rx_socket.recv_from(&mut buf).await {
                    Ok((len, src_addr)) => {
                        rx_engine.packets_in.fetch_add(1, Ordering::Relaxed);
                        rx_engine.bytes_in.fetch_add(len as u64, Ordering::Relaxed);
                        if !rx_engine.check_rate_limit(src_addr) {
                            rx_engine.dropped_ratelimit.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        rx_engine
                            .handle_packet(&rx_socket, &buf[..len], src_addr, &rx_damages)
                            .await;
                    }
                    Err(e) => {
                        warn!("[LOBBY-{}] UDP recv error: {}", rx_engine.lobby_id, e);
                    }
                }
            }
        });

        let mut interval = tokio::time::interval(Duration::from_micros(self.tick_budget_us));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut server_tick: u32 = 0;
        let mut emission_radius: f32 = 4000.0;
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::with_capacity(512);
        let mut send_buf = Vec::with_capacity(1024);

        loop {
            interval.tick().await;
            if self.draining.load(Ordering::Relaxed) {
                let addrs: Vec<SocketAddr> = {
                    let players = self.players.lock().unwrap();
                    players.values().map(|p| p.addr).collect()
                };
                let abort_pkt = [PKT_MATCH_ABORTED, 0x01];
                for addr in addrs {
                    let _ = socket.send_to(&abort_pkt, addr).await;
                }
                info!(
                    "[LOBBY-{}] Draining complete: notified connected clients and stopping UDP loop.",
                    self.lobby_id
                );
                break Ok(());
            }
            let tick_start = Instant::now();
            server_tick = server_tick.wrapping_add(1);

            emission_radius -= 0.025;
            if emission_radius < 250.0 {
                emission_radius = 4000.0;
            }

            let (player_list, damages_to_send, active_count) = {
                let mut players = self.players.lock().unwrap();
                let now = Instant::now();
                players.retain(|_, p| now.duration_since(p.last_seen) < Duration::from_secs(15));

                let r_sq = emission_radius * emission_radius;
                for p in players.values_mut() {
                    let dist_sq = p.x * p.x + p.y * p.y;
                    if dist_sq > r_sq {
                        p.hp = (p.hp - 0.08).max(1.0);
                    }
                }

                grid.clear();
                for p in players.values() {
                    let cx = (p.x / CELL_SIZE).floor() as i32;
                    let cy = (p.y / CELL_SIZE).floor() as i32;
                    grid.entry((cx, cy)).or_default().push(p.id);
                }

                {
                    let mut hist = self.history.lock().unwrap();
                    hist.push_frame(players.values());
                }

                let damages = {
                    let mut d = pending_damages.lock().unwrap();
                    std::mem::take(&mut *d)
                };

                let list: Vec<PlayerState> = players.values().cloned().collect();
                (list, damages, players.len())
            };

            let player_map: HashMap<u32, &PlayerState> =
                player_list.iter().map(|p| (p.id, p)).collect();

            for dmg in &damages_to_send {
                let mut pkt = [0u8; 18];
                pkt[0] = PKT_DAMAGE_EVENT;
                pkt[1..5].copy_from_slice(&dmg.attacker_id.to_le_bytes());
                pkt[5..9].copy_from_slice(&dmg.target_id.to_le_bytes());
                pkt[9] = dmg.bone_id;
                pkt[10..14].copy_from_slice(&dmg.damage.to_le_bytes());
                pkt[14..18].copy_from_slice(&dmg.remaining_hp.to_le_bytes());

                if let Some(att) = player_map.get(&dmg.attacker_id) {
                    if let Ok(n) = socket.send_to(&pkt, att.addr).await {
                        self.packets_out.fetch_add(1, Ordering::Relaxed);
                        self.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                    }
                }
                if let Some(tgt) = player_map.get(&dmg.target_id) {
                    if let Ok(n) = socket.send_to(&pkt, tgt.addr).await {
                        self.packets_out.fetch_add(1, Ordering::Relaxed);
                        self.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                    }
                }
            }

            let mut nearby: Vec<(f32, &PlayerState)> = Vec::with_capacity(64);
            for p in &player_list {
                let cx = (p.x / CELL_SIZE).floor() as i32;
                let cy = (p.y / CELL_SIZE).floor() as i32;

                nearby.clear();
                for dx in -2..=2 {
                    for dy in -2..=2 {
                        if let Some(cell_ids) = grid.get(&(cx + dx, cy + dy)) {
                            for &other_id in cell_ids {
                                if other_id == p.id {
                                    continue;
                                }
                                if let Some(&other) = player_map.get(&other_id) {
                                    let ddx = other.x - p.x;
                                    let ddy = other.y - p.y;
                                    nearby.push((ddx * ddx + ddy * ddy, other));
                                }
                            }
                        }
                    }
                }

                if nearby.len() > MAX_AOI_ACTORS {
                    nearby.select_nth_unstable_by(MAX_AOI_ACTORS, |a, b| {
                        a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    nearby.truncate(MAX_AOI_ACTORS);
                }

                send_buf.clear();
                send_buf.push(PKT_STATE_SNAPSHOT);
                send_buf.extend_from_slice(&server_tick.to_le_bytes());
                send_buf.extend_from_slice(&p.last_client_ts_us.to_le_bytes());
                send_buf.extend_from_slice(&emission_radius.to_le_bytes());
                let count = nearby.len() as u16;
                send_buf.extend_from_slice(&count.to_le_bytes());

                for &(_, other) in &nearby {
                    send_buf.extend_from_slice(&other.id.to_le_bytes());
                    send_buf.extend_from_slice(&other.x.to_le_bytes());
                    send_buf.extend_from_slice(&other.y.to_le_bytes());
                    send_buf.extend_from_slice(&other.z.to_le_bytes());
                    send_buf.extend_from_slice(&other.yaw.to_le_bytes());
                    send_buf.extend_from_slice(&other.hp.to_le_bytes());
                    send_buf.push(other.flags);
                }

                match socket.send_to(&send_buf, p.addr).await {
                    Ok(n) => {
                        self.packets_out.fetch_add(1, Ordering::Relaxed);
                        self.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                    }
                    Err(e) => {
                        error!("[LOBBY-{}] UDP send error: {}", self.lobby_id, e);
                    }
                }
            }

            let tick_us = tick_start.elapsed().as_micros() as u64;
            self.record_tick_metrics(tick_us, active_count, emission_radius);
        }
    }

    async fn handle_packet(
        &self,
        socket: &UdpSocket,
        data: &[u8],
        src_addr: SocketAddr,
        pending_damages: &Arc<Mutex<Vec<PendingDamage>>>,
    ) {
        if data.is_empty() || data.len() > 512 {
            self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
            return;
        }
        match data[0] {
            PKT_HANDSHAKE if data.len() == 9 => {
                if self.draining.load(Ordering::Relaxed) {
                    return;
                }
                let _player_id = u32::from_le_bytes(data[1..5].try_into().unwrap());
                let req_lobby = u32::from_le_bytes(data[5..9].try_into().unwrap());
                if req_lobby != self.lobby_id {
                    self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
                    return;
                }

                // Anti-amplification: issue stateless 27-byte challenge cookie without allocating PlayerState
                let bucket = Self::current_bucket();
                let cookie = self.compute_cookie(src_addr, bucket);
                let mut challenge = [0u8; 27];
                challenge[0] = PKT_CHALLENGE;
                challenge[1..3].copy_from_slice(&self.min_protocol_version.to_le_bytes());
                challenge[3..19].copy_from_slice(&cookie);
                challenge[19..23].copy_from_slice(&self.lobby_id.to_le_bytes());
                challenge[23..27].copy_from_slice(&bucket.to_le_bytes());
                if let Ok(n) = socket.send_to(&challenge, src_addr).await {
                    self.packets_out.fetch_add(1, Ordering::Relaxed);
                    self.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                }
            }
            PKT_HANDSHAKE_COMPLETE if data.len() >= 29 => {
                if self.draining.load(Ordering::Relaxed) {
                    return;
                }
                let proto_ver = u16::from_le_bytes(data[1..3].try_into().unwrap());
                if proto_ver < self.min_protocol_version {
                    let mut upd = [0u8; 3];
                    upd[0] = PKT_UPDATE_REQUIRED;
                    upd[1..3].copy_from_slice(&self.min_protocol_version.to_le_bytes());
                    let _ = socket.send_to(&upd, src_addr).await;
                    return;
                }

                let player_id = u32::from_le_bytes(data[3..7].try_into().unwrap());
                let req_lobby = u32::from_le_bytes(data[7..11].try_into().unwrap());
                let mut client_cookie = [0u8; 16];
                client_cookie.copy_from_slice(&data[11..27]);
                let ticket_len = u16::from_le_bytes(data[27..29].try_into().unwrap()) as usize;

                if req_lobby != self.lobby_id || player_id == 0 || data.len() != 29 + ticket_len {
                    self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
                    return;
                }

                let now_bucket = Self::current_bucket();
                let valid_cookie = client_cookie == self.compute_cookie(src_addr, now_bucket)
                    || client_cookie == self.compute_cookie(src_addr, now_bucket.saturating_sub(1));
                if !valid_cookie {
                    self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
                    return;
                }

                if let Some(verifier) = &self.ticket_verifier {
                    let ticket: AllocationTicket = match serde_json::from_slice(&data[29..]) {
                        Ok(t) => t,
                        Err(_) => {
                            self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
                            return;
                        }
                    };
                    let now_ts = chrono::Utc::now().timestamp();
                    if verifier
                        .verify_and_consume(&ticket, self.lobby_id, now_ts)
                        .is_err()
                    {
                        self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                }

                let angle = (player_id as f32) * 2.3999632;
                let radius = ((player_id % 300) as f32).sqrt() * 25.0;
                let sx = radius * angle.cos();
                let sy = radius * angle.sin();
                let sz = 10.0;

                {
                    let mut players = self.players.lock().unwrap();
                    if players.len() < self.max_players || players.contains_key(&player_id) {
                        players.insert(
                            player_id,
                            PlayerState {
                                id: player_id,
                                addr: src_addr,
                                x: sx,
                                y: sy,
                                z: sz,
                                yaw: 0.0,
                                pitch: 0.0,
                                vx: 0.0,
                                vy: 0.0,
                                vz: 0.0,
                                hp: 100.0,
                                flags: 0,
                                last_seq: 0,
                                last_client_ts_us: 0,
                                last_seen: Instant::now(),
                            },
                        );
                    } else {
                        return;
                    }
                }

                let mut ack = [0u8; 21];
                ack[0] = PKT_HANDSHAKE_ACK;
                ack[1..5].copy_from_slice(&player_id.to_le_bytes());
                ack[5..9].copy_from_slice(&self.lobby_id.to_le_bytes());
                ack[9..13].copy_from_slice(&sx.to_le_bytes());
                ack[13..17].copy_from_slice(&sy.to_le_bytes());
                ack[17..21].copy_from_slice(&sz.to_le_bytes());
                if let Ok(n) = socket.send_to(&ack, src_addr).await {
                    self.packets_out.fetch_add(1, Ordering::Relaxed);
                    self.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                }
            }
            PKT_TRANSFORM if data.len() == 50 => {
                let player_id = u32::from_le_bytes(data[1..5].try_into().unwrap());
                let seq = u32::from_le_bytes(data[5..9].try_into().unwrap());
                let client_ts_us = u64::from_le_bytes(data[9..17].try_into().unwrap());
                let x = f32::from_le_bytes(data[17..21].try_into().unwrap());
                let y = f32::from_le_bytes(data[21..25].try_into().unwrap());
                let z = f32::from_le_bytes(data[25..29].try_into().unwrap());
                let yaw = f32::from_le_bytes(data[29..33].try_into().unwrap());
                let pitch = f32::from_le_bytes(data[33..37].try_into().unwrap());
                let vx = f32::from_le_bytes(data[37..41].try_into().unwrap());
                let vy = f32::from_le_bytes(data[41..45].try_into().unwrap());
                let vz = f32::from_le_bytes(data[45..49].try_into().unwrap());
                let flags = data[49];

                if !x.is_finite()
                    || !y.is_finite()
                    || !z.is_finite()
                    || !yaw.is_finite()
                    || !pitch.is_finite()
                    || !vx.is_finite()
                    || !vy.is_finite()
                    || !vz.is_finite()
                {
                    self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
                    return;
                }

                let clamped_x = x.clamp(-4000.0, 4000.0);
                let clamped_y = y.clamp(-4000.0, 4000.0);
                let clamped_z = z.clamp(-500.0, 2000.0);
                {
                    let mut ac = self.anticheat.lock().unwrap();
                    let state = ac.players.entry(player_id).or_default();
                    if !state.validate_movement(clamped_x, clamped_y, clamped_z, Instant::now()) {
                        self.anticheat_violations.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                }

                let mut players = self.players.lock().unwrap();
                if let Some(p) = players.get_mut(&player_id) {
                    if seq >= p.last_seq || p.last_seq.wrapping_sub(seq) > 1000 {
                        p.addr = src_addr;
                        p.last_seq = seq;
                        p.last_client_ts_us = client_ts_us;
                        p.x = clamped_x;
                        p.y = clamped_y;
                        p.z = clamped_z;
                        p.yaw = yaw;
                        p.pitch = pitch;
                        p.vx = vx.clamp(-50.0, 50.0);
                        p.vy = vy.clamp(-50.0, 50.0);
                        p.vz = vz.clamp(-50.0, 50.0);
                        p.flags = flags;
                        p.last_seen = Instant::now();
                    }
                }
            }
            PKT_WEAPON_FIRE if data.len() == 43 => {
                let attacker_id = u32::from_le_bytes(data[1..5].try_into().unwrap());
                let _seq = u32::from_le_bytes(data[5..9].try_into().unwrap());
                let client_ts_us = u64::from_le_bytes(data[9..17].try_into().unwrap());
                let weapon_id = u16::from_le_bytes(data[17..19].try_into().unwrap());
                let ox = f32::from_le_bytes(data[19..23].try_into().unwrap());
                let oy = f32::from_le_bytes(data[23..27].try_into().unwrap());
                let oz = f32::from_le_bytes(data[27..31].try_into().unwrap());
                let dx = f32::from_le_bytes(data[31..35].try_into().unwrap());
                let dy = f32::from_le_bytes(data[35..39].try_into().unwrap());
                let dz = f32::from_le_bytes(data[39..43].try_into().unwrap());

                if !ox.is_finite()
                    || !oy.is_finite()
                    || !oz.is_finite()
                    || !dx.is_finite()
                    || !dy.is_finite()
                    || !dz.is_finite()
                {
                    self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                let len_sq = dx * dx + dy * dy + dz * dz;
                if len_sq < 1e-6 {
                    self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                {
                    let mut ac = self.anticheat.lock().unwrap();
                    let state = ac.players.entry(attacker_id).or_default();
                    if !state.validate_fire_rate(weapon_id, Instant::now()) {
                        self.anticheat_violations.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                }
                self.shots_fired.fetch_add(1, Ordering::Relaxed);

                let inv_len = 1.0 / len_sq.sqrt();
                let (ndx, ndy, ndz) = (dx * inv_len, dy * inv_len, dz * inv_len);
                let inv_dx = if ndx.abs() > 1e-6 { 1.0 / ndx } else { 1e9 };
                let inv_dy = if ndy.abs() > 1e-6 { 1.0 / ndy } else { 1e9 };
                let inv_dz = if ndz.abs() > 1e-6 { 1.0 / ndz } else { 1e9 };

                // 1. Raycast against static world AABB obstacles first to find max unobstructed range
                let mut max_range = 300.0_f32;
                let origin = [ox, oy, oz];
                let inv_dir = [inv_dx, inv_dy, inv_dz];
                for obs in self.obstacles.iter() {
                    if let Some(t_obs) = obs.intersect_ray(origin, inv_dir, max_range) {
                        if t_obs < max_range {
                            max_range = t_obs;
                        }
                    }
                }

                let hit_radius_sq = 0.75_f32 * 0.75_f32;
                let mut closest_hit: Option<(u32, f32)> = None;
                let mut hit_result: Option<PendingDamage> = None;

                {
                    let mut players = self.players.lock().unwrap();
                    if let Some(att) = players.get_mut(&attacker_id) {
                        att.last_client_ts_us = client_ts_us;
                        att.last_seen = Instant::now();
                    } else {
                        return;
                    }

                    // 2. Lag-compensation rewind: look up historical positions ~2 ticks back
                    //    Lock order matches tick loop (players -> history) with zero heap allocations.
                    {
                        let hist = self.history.lock().unwrap();
                        let rewind_frame = hist.rewind_frame(2);

                        for p in players.values() {
                            if p.id == attacker_id {
                                continue;
                            }
                            let (px, py, pz) = rewind_frame
                                .and_then(|f| f.lookup(p.id))
                                .unwrap_or((p.x, p.y, p.z));
                            let vx = px - ox;
                            let vy = py - oy;
                            let vz = pz - oz;
                            let t = vx * ndx + vy * ndy + vz * ndz;
                            if t < 0.0 || t > max_range {
                                continue;
                            }
                            let perp_sq = (vx * vx + vy * vy + vz * vz) - t * t;
                            if perp_sq <= hit_radius_sq
                                && closest_hit.is_none_or(|(_, best_t)| t < best_t)
                            {
                                closest_hit = Some((p.id, t));
                            }
                        }
                    }

                    if let Some((target_id, _)) = closest_hit {
                        if let Some(target) = players.get_mut(&target_id) {
                            let base_dmg = match weapon_id {
                                1 => 28.0,
                                2 => 34.0,
                                3 => 65.0,
                                _ => 24.0,
                            };
                            target.hp -= base_dmg;
                            if target.hp <= 0.0 {
                                target.hp = 100.0;
                            }
                            self.hits_total.fetch_add(1, Ordering::Relaxed);
                            hit_result = Some(PendingDamage {
                                attacker_id,
                                target_id,
                                bone_id: 1,
                                damage: base_dmg,
                                remaining_hp: target.hp,
                            });
                        }
                    }
                }

                if let Some(dmg) = hit_result {
                    pending_damages.lock().unwrap().push(dmg);
                }
            }
            PKT_PING if data.len() == 13 => {
                let mut pong = [0u8; 13];
                pong[0] = PKT_PONG;
                pong[1..13].copy_from_slice(&data[1..13]);
                if let Ok(n) = socket.send_to(&pong, src_addr).await {
                    self.packets_out.fetch_add(1, Ordering::Relaxed);
                    self.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                }
            }
            _ => {
                self.dropped_malformed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn record_tick_metrics(&self, tick_us: u64, active_count: usize, emission_radius: f32) {
        let mut samples = self.tick_samples.lock().unwrap();
        if samples.len() >= 1800 {
            samples.remove(0);
        }
        samples.push(tick_us);

        let mut sorted = samples.clone();
        sorted.sort_unstable();
        let n = sorted.len();
        let p50 = sorted[n / 2];
        let p95 = sorted[(n * 95) / 100];
        let p99 = sorted[(n * 99) / 100];

        let mut t = self.telemetry.lock().unwrap();
        t.active_players = active_count;
        t.total_ticks += 1;
        t.last_tick_us = tick_us;
        let total = t.total_ticks as f64;
        t.avg_tick_us = ((t.avg_tick_us * (total - 1.0)) + tick_us as f64) / total;
        t.p50_tick_us = p50;
        t.p95_tick_us = p95;
        t.p99_tick_us = p99;
        if tick_us > t.max_tick_us {
            t.max_tick_us = tick_us;
        }
        if tick_us > self.tick_budget_us {
            t.tick_overruns += 1;
        }
        t.emission_radius = emission_radius;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aabb_ray_hit_and_miss() {
        let box_obs = Aabb {
            min_x: 10.0,
            min_y: -2.0,
            min_z: 0.0,
            max_x: 14.0,
            max_y: 2.0,
            max_z: 5.0,
        };
        // Ray along +X from origin hits at t = 10.0
        let hit = box_obs.intersect_ray([0.0, 0.0, 2.0], [1.0, 1e9, 1e9], 100.0);
        assert_eq!(hit, Some(10.0));

        // Ray along +Y misses
        let miss = box_obs.intersect_ray([0.0, 0.0, 2.0], [1e9, 1.0, 1e9], 100.0);
        assert_eq!(miss, None);
    }

    #[test]
    fn test_lobby_telemetry_defaults() {
        let engine = LobbyEngine::new(7, 300, 60);
        let t = engine.get_telemetry();
        assert_eq!(t.lobby_id, 7);
        assert_eq!(t.max_players, 300);
        assert_eq!(t.tick_rate_hz, 60);
        assert_eq!(t.tick_budget_us, 16_666);
        assert_eq!(t.tick_overruns, 0);
    }

    #[test]
    fn test_lag_comp_ring_buffer_rewind_and_wrap() {
        let mut ring = LagCompRingBuffer::new(4);
        let addr: SocketAddr = "127.0.0.1:9000".parse().unwrap();
        let make_player = |id: u32, x: f32| PlayerState {
            id,
            addr,
            x,
            y: x * 2.0,
            z: 10.0,
            yaw: 0.0,
            pitch: 0.0,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            hp: 100.0,
            flags: 0,
            last_seq: 0,
            last_client_ts_us: 0,
            last_seen: Instant::now(),
        };

        assert!(ring.rewind_frame(2).is_none());

        for tick in 0..75u32 {
            let p_hi = make_player(42, tick as f32);
            let p_lo = make_player(7, (tick * 10) as f32);
            ring.push_frame([&p_hi, &p_lo].into_iter());

            if tick < 2 {
                assert!(ring.rewind_frame(2).is_none());
            } else {
                let frame = ring.rewind_frame(2).expect("frame 2 ticks back must exist");
                let expected_tick = (tick - 2) as f32;
                assert_eq!(
                    frame.lookup(42),
                    Some((expected_tick, expected_tick * 2.0, 10.0))
                );
                assert_eq!(
                    frame.lookup(7),
                    Some((expected_tick * 10.0, expected_tick * 20.0, 10.0))
                );
                assert_eq!(frame.lookup(999), None);
            }
        }
    }
}
