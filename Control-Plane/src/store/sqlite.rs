use async_trait::async_trait;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tracing::info;

use super::{ControlPlaneStore, NewBan, StoreError};
use crate::models::{
    Account, AntiCheatFlag, BanCheckResult, ChatMessagePayload, Clan, FormedMatch,
    GameServerInstance, Loadout, MatchAssignment, MatchResultPayload, MatchTicket,
};

#[derive(Clone)]
pub struct SqliteStore {
    conn: Arc<Mutex<Connection>>,
}

impl SqliteStore {
    pub fn new(path: &str) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA cache_size = -64000;
             PRAGMA temp_store = MEMORY;",
        )?;

        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.migrate()?;
        info!(
            "[STORE:SQLITE] Schema migrations applied successfully ({})",
            path
        );
        Ok(store)
    }

    fn migrate(&self) -> Result<(), StoreError> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS accounts (
                id TEXT PRIMARY KEY,
                callsign TEXT UNIQUE NOT NULL,
                faction TEXT NOT NULL,
                hwid TEXT NOT NULL,
                ip_address TEXT NOT NULL,
                mmr INTEGER NOT NULL DEFAULT 1000,
                rank_tier TEXT NOT NULL DEFAULT 'Rookie',
                created_at TEXT NOT NULL,
                is_banned INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS loadouts (
                id TEXT PRIMARY KEY,
                account_id TEXT UNIQUE NOT NULL,
                primary_weapon TEXT NOT NULL,
                secondary_weapon TEXT NOT NULL,
                armor_suit TEXT NOT NULL,
                anomaly_detector TEXT NOT NULL,
                attachments_json TEXT NOT NULL DEFAULT '{}',
                updated_at TEXT NOT NULL,
                FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS game_servers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                host TEXT NOT NULL,
                port INTEGER NOT NULL,
                region TEXT NOT NULL,
                status TEXT NOT NULL,
                current_players INTEGER NOT NULL DEFAULT 0,
                max_players INTEGER NOT NULL DEFAULT 60,
                ping_ms INTEGER NOT NULL DEFAULT 40,
                cpu_percent REAL NOT NULL DEFAULT 0.0,
                memory_mb INTEGER NOT NULL DEFAULT 0,
                last_heartbeat TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS reports (
                id TEXT PRIMARY KEY,
                reporter_id TEXT NOT NULL,
                reported_id TEXT NOT NULL,
                reason TEXT NOT NULL,
                details TEXT NOT NULL,
                match_id TEXT,
                timestamp TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'PENDING'
            );

            CREATE TABLE IF NOT EXISTS bans (
                id TEXT PRIMARY KEY,
                target_account_id TEXT NOT NULL,
                hwid TEXT,
                ip_address TEXT,
                ban_type TEXT NOT NULL,
                reason TEXT NOT NULL,
                issued_by TEXT NOT NULL,
                expires_at TEXT,
                created_at TEXT NOT NULL,
                is_active INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS chat_messages (
                id TEXT PRIMARY KEY,
                channel_type TEXT NOT NULL,
                channel_id TEXT NOT NULL,
                sender_id TEXT NOT NULL,
                sender_callsign TEXT NOT NULL,
                sender_faction TEXT NOT NULL,
                content TEXT NOT NULL,
                timestamp TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS matchmaking_tickets (
                account_id TEXT PRIMARY KEY,
                ticket_id TEXT NOT NULL,
                callsign TEXT NOT NULL,
                mmr INTEGER NOT NULL,
                preferred_region TEXT NOT NULL,
                party_size INTEGER NOT NULL,
                queued_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS match_assignments (
                account_id TEXT PRIMARY KEY,
                match_id TEXT NOT NULL,
                region TEXT NOT NULL,
                server_host TEXT NOT NULL,
                server_port INTEGER NOT NULL,
                lobby_id INTEGER NOT NULL,
                assigned_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS match_results (
                match_id TEXT PRIMARY KEY,
                region TEXT NOT NULL,
                winner_account_id TEXT,
                duration_secs INTEGER NOT NULL,
                total_eliminations INTEGER NOT NULL,
                recorded_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS clans (
                id TEXT PRIMARY KEY,
                name TEXT UNIQUE NOT NULL,
                tag TEXT UNIQUE NOT NULL,
                owner_account_id TEXT NOT NULL,
                faction TEXT NOT NULL DEFAULT 'Loners',
                server_host TEXT NOT NULL DEFAULT '127.0.0.1',
                server_port INTEGER NOT NULL DEFAULT 7777,
                server_region TEXT NOT NULL DEFAULT 'EU_CENTRAL',
                game_mode TEXT NOT NULL DEFAULT 'FIVEM_BR',
                max_players INTEGER NOT NULL DEFAULT 60,
                current_players INTEGER NOT NULL DEFAULT 0,
                ping_ms INTEGER NOT NULL DEFAULT 32,
                status TEXT NOT NULL DEFAULT 'ONLINE',
                ed25519_pubkey TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS clan_members (
                account_id TEXT PRIMARY KEY,
                clan_id TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'MEMBER',
                joined_at TEXT NOT NULL,
                FOREIGN KEY (clan_id) REFERENCES clans(id) ON DELETE CASCADE,
                FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS anticheat_flags (
                id TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                lobby_id INTEGER NOT NULL DEFAULT 1,
                reason TEXT NOT NULL,
                severity TEXT NOT NULL DEFAULT 'MEDIUM',
                details TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_chat_channel ON chat_messages(channel_type, channel_id, timestamp);
            CREATE INDEX IF NOT EXISTS idx_bans_hwid ON bans(hwid, is_active);
            CREATE INDEX IF NOT EXISTS idx_bans_ip ON bans(ip_address, is_active);
            CREATE INDEX IF NOT EXISTS idx_servers_status ON game_servers(status, region);
            CREATE INDEX IF NOT EXISTS idx_mm_region_mmr ON matchmaking_tickets(preferred_region, mmr, queued_at);
            CREATE INDEX IF NOT EXISTS idx_ac_flags_created ON anticheat_flags(created_at DESC);",
        )?;

        // Safe additive column migration for existing SQLite databases
        let _ = conn.execute("ALTER TABLE accounts ADD COLUMN password_hash TEXT", []);

        let count: i64 = conn.query_row("SELECT count(*) FROM game_servers", [], |r| r.get(0))?;
        if count == 0 {
            let now = chrono::Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO game_servers (id, name, host, port, region, status, current_players, max_players, ping_ms, cpu_percent, memory_mb, last_heartbeat)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    "srv-eu-central-01",
                    "Dead Zone Frankfurt Primary #1",
                    "127.0.0.1",
                    7777,
                    "EU_CENTRAL",
                    "ONLINE",
                    0,
                    300,
                    32,
                    0.0,
                    0,
                    now
                ],
            )?;
        }
        Ok(())
    }

    async fn run_blocking<F, T>(&self, f: F) -> Result<T, StoreError>
    where
        F: FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
        T: Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = conn.lock().unwrap();
            f(&mut guard)
        })
        .await
        .map_err(|e| StoreError(format!("spawn_blocking failed: {e}")))?
    }
}

#[async_trait]
impl ControlPlaneStore for SqliteStore {
    async fn ping(&self) -> Result<(), StoreError> {
        self.run_blocking(|conn| {
            let _: i64 = conn.query_row("SELECT 1", [], |r| r.get(0))?;
            Ok(())
        })
        .await
    }

    async fn checkpoint(&self) -> Result<(), StoreError> {
        self.run_blocking(|conn| {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        })
        .await
    }

    async fn get_account_by_callsign(&self, callsign: &str) -> Result<Option<Account>, StoreError> {
        let cs = callsign.to_string();
        self.run_blocking(move |conn| {
            let res = conn.query_row(
                "SELECT a.id, a.callsign, a.faction, a.hwid, a.ip_address, a.mmr, a.rank_tier, a.created_at, a.is_banned, c.id, c.tag
                 FROM accounts a
                 LEFT JOIN clan_members cm ON cm.account_id = a.id
                 LEFT JOIN clans c ON c.id = cm.clan_id
                 WHERE a.callsign = ?1",
                params![cs],
                |row| {
                    Ok(Account {
                        id: row.get(0)?,
                        callsign: row.get(1)?,
                        faction: row.get(2)?,
                        hwid: row.get(3)?,
                        ip_address: row.get(4)?,
                        mmr: row.get(5)?,
                        rank_tier: row.get(6)?,
                        created_at: row.get(7)?,
                        is_banned: row.get::<_, i32>(8)? != 0,
                        clan_id: row.get(9)?,
                        clan_tag: row.get(10)?,
                    })
                },
            );
            match res {
                Ok(acc) => Ok(Some(acc)),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    async fn get_or_create_account(
        &self,
        callsign: &str,
        faction: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<Account, StoreError> {
        let callsign = callsign.to_string();
        let faction = faction.to_string();
        let hwid = hwid.to_string();
        let ip = ip.to_string();
        self.run_blocking(move |conn| {
            let existing = conn.query_row(
                "SELECT a.id, a.callsign, a.faction, a.hwid, a.ip_address, a.mmr, a.rank_tier, a.created_at, a.is_banned, c.id, c.tag
                 FROM accounts a
                 LEFT JOIN clan_members cm ON cm.account_id = a.id
                 LEFT JOIN clans c ON c.id = cm.clan_id
                 WHERE a.callsign = ?1",
                params![callsign],
                |row| {
                    Ok(Account {
                        id: row.get(0)?,
                        callsign: row.get(1)?,
                        faction: row.get(2)?,
                        hwid: row.get(3)?,
                        ip_address: row.get(4)?,
                        mmr: row.get(5)?,
                        rank_tier: row.get(6)?,
                        created_at: row.get(7)?,
                        is_banned: row.get::<_, i32>(8)? != 0,
                        clan_id: row.get(9)?,
                        clan_tag: row.get(10)?,
                    })
                },
            );

            match existing {
                Ok(acc) => Ok(acc),
                Err(rusqlite::Error::QueryReturnedNoRows) => {
                    let new_id = uuid::Uuid::new_v4().to_string();
                    let now = chrono::Utc::now().to_rfc3339();
                    conn.execute(
                        "INSERT INTO accounts (id, callsign, faction, hwid, ip_address, mmr, rank_tier, created_at, is_banned)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
                        params![new_id, callsign, faction, hwid, ip, 1000, "Rookie", now],
                    )?;

                    let loadout_id = uuid::Uuid::new_v4().to_string();
                    conn.execute(
                        "INSERT INTO loadouts (id, account_id, primary_weapon, secondary_weapon, armor_suit, anomaly_detector, attachments_json, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![
                            loadout_id,
                            new_id,
                            "AK-74M Tactical",
                            "Makarov PM Silenced",
                            "Sunrise Stalker Suit",
                            "Echo Anomaly Detector",
                            "{\"optic\": \"Holographic Sight\", \"magazine\": \"60-Round Dual Drum\", \"muzzle\": \"Tactical Suppressor\"}",
                            now
                        ],
                    )?;

                    Ok(Account {
                        id: new_id,
                        callsign,
                        faction,
                        hwid,
                        ip_address: ip,
                        mmr: 1000,
                        rank_tier: "Rookie".to_string(),
                        created_at: now,
                        is_banned: false,
                        clan_id: None,
                        clan_tag: None,
                    })
                }
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    async fn check_security_ban(
        &self,
        account_id: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<BanCheckResult, StoreError> {
        let account_id = account_id.to_string();
        let hwid = hwid.to_string();
        let ip = ip.to_string();
        self.run_blocking(move |conn| {
            let now = chrono::Utc::now().to_rfc3339();
            let ban = conn.query_row(
                "SELECT reason, expires_at FROM bans
                 WHERE is_active = 1
                   AND (expires_at IS NULL OR expires_at > ?4)
                   AND (target_account_id = ?1 OR hwid = ?2 OR ip_address = ?3)
                 ORDER BY created_at DESC LIMIT 1",
                params![account_id, hwid, ip, now],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
            );

            match ban {
                Ok((reason, expires_at)) => Ok(BanCheckResult {
                    is_banned: true,
                    reason: Some(reason),
                    expires_at,
                }),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(BanCheckResult {
                    is_banned: false,
                    reason: None,
                    expires_at: None,
                }),
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    async fn insert_ban(&self, ban: NewBan<'_>) -> Result<String, StoreError> {
        let target_id = ban.target_id.to_string();
        let hwid = ban.hwid.map(str::to_string);
        let ip = ban.ip.map(str::to_string);
        let ban_type = ban.ban_type.to_string();
        let reason = ban.reason.to_string();
        let issued_by = ban.issued_by.to_string();
        let duration_hours = ban.duration_hours;

        self.run_blocking(move |conn| {
            let id = uuid::Uuid::new_v4().to_string();
            let now = chrono::Utc::now();
            let created_at = now.to_rfc3339();
            let expires_at = duration_hours.map(|h| (now + chrono::Duration::hours(h)).to_rfc3339());

            conn.execute(
                "INSERT INTO bans (id, target_account_id, hwid, ip_address, ban_type, reason, issued_by, expires_at, created_at, is_active)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)",
                params![id, target_id, hwid, ip, ban_type, reason, issued_by, expires_at, created_at],
            )?;

            conn.execute(
                "UPDATE accounts SET is_banned = 1 WHERE id = ?1",
                params![target_id],
            )?;

            Ok(id)
        })
        .await
    }

    async fn get_loadout(&self, account_id: &str) -> Result<Option<Loadout>, StoreError> {
        let account_id = account_id.to_string();
        self.run_blocking(move |conn| {
            let res = conn.query_row(
                "SELECT id, account_id, primary_weapon, secondary_weapon, armor_suit, anomaly_detector, attachments_json, updated_at
                 FROM loadouts WHERE account_id = ?1",
                params![account_id],
                |row| {
                    Ok(Loadout {
                        id: row.get(0)?,
                        account_id: row.get(1)?,
                        primary_weapon: row.get(2)?,
                        secondary_weapon: row.get(3)?,
                        armor_suit: row.get(4)?,
                        anomaly_detector: row.get(5)?,
                        attachments_json: row.get(6)?,
                        updated_at: row.get(7)?,
                    })
                },
            );
            match res {
                Ok(l) => Ok(Some(l)),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    async fn update_loadout(
        &self,
        account_id: &str,
        primary: &str,
        secondary: &str,
        armor: &str,
        detector: &str,
        attachments: &str,
    ) -> Result<bool, StoreError> {
        let account_id = account_id.to_string();
        let primary = primary.to_string();
        let secondary = secondary.to_string();
        let armor = armor.to_string();
        let detector = detector.to_string();
        let attachments = attachments.to_string();

        self.run_blocking(move |conn| {
            let now = chrono::Utc::now().to_rfc3339();
            let updated = conn.execute(
                "UPDATE loadouts SET primary_weapon = ?1, secondary_weapon = ?2, armor_suit = ?3, anomaly_detector = ?4, attachments_json = ?5, updated_at = ?6
                 WHERE account_id = ?7",
                params![primary, secondary, armor, detector, attachments, now, account_id],
            )?;
            Ok(updated > 0)
        })
        .await
    }

    async fn insert_report(
        &self,
        reporter: &str,
        reported: &str,
        reason: &str,
        details: &str,
        match_id: Option<&str>,
    ) -> Result<String, StoreError> {
        let reporter = reporter.to_string();
        let reported = reported.to_string();
        let reason = reason.to_string();
        let details = details.to_string();
        let match_id = match_id.map(str::to_string);

        self.run_blocking(move |conn| {
            let id = uuid::Uuid::new_v4().to_string();
            let now = chrono::Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO reports (id, reporter_id, reported_id, reason, details, match_id, timestamp, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'PENDING')",
                params![id, reporter, reported, reason, details, match_id, now],
            )?;
            Ok(id)
        })
        .await
    }

    async fn save_chat_message(&self, msg: &ChatMessagePayload) -> Result<(), StoreError> {
        let msg = msg.clone();
        self.run_blocking(move |conn| {
            conn.execute(
                "INSERT INTO chat_messages (id, channel_type, channel_id, sender_id, sender_callsign, sender_faction, content, timestamp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    msg.id,
                    msg.channel_type,
                    msg.channel_id,
                    msg.sender_id,
                    msg.sender_callsign,
                    msg.sender_faction,
                    msg.content,
                    msg.timestamp
                ],
            )?;
            Ok(())
        })
        .await
    }

    async fn get_recent_chat(
        &self,
        channel_type: &str,
        channel_id: &str,
        limit: u32,
    ) -> Result<Vec<ChatMessagePayload>, StoreError> {
        let channel_type = channel_type.to_string();
        let channel_id = channel_id.to_string();
        let safe_limit = limit.clamp(1, 200);

        self.run_blocking(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, channel_type, channel_id, sender_id, sender_callsign, sender_faction, content, timestamp
                 FROM chat_messages
                 WHERE channel_type = ?1 AND channel_id = ?2
                 ORDER BY timestamp DESC LIMIT ?3",
            )?;

            let iter = stmt.query_map(params![channel_type, channel_id, safe_limit], |row| {
                Ok(ChatMessagePayload {
                    id: row.get(0)?,
                    channel_type: row.get(1)?,
                    channel_id: row.get(2)?,
                    sender_id: row.get(3)?,
                    sender_callsign: row.get(4)?,
                    sender_faction: row.get(5)?,
                    content: row.get(6)?,
                    timestamp: row.get(7)?,
                })
            })?;

            let mut messages = Vec::new();
            for m in iter {
                messages.push(m?);
            }
            messages.reverse();
            Ok(messages)
        })
        .await
    }

    async fn get_servers(&self) -> Result<Vec<GameServerInstance>, StoreError> {
        self.run_blocking(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, host, port, region, status, current_players, max_players, ping_ms, cpu_percent, memory_mb, last_heartbeat
                 FROM game_servers ORDER BY ping_ms ASC",
            )?;
            let iter = stmt.query_map([], |row| {
                Ok(GameServerInstance {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    host: row.get(2)?,
                    port: row.get(3)?,
                    region: row.get(4)?,
                    status: row.get(5)?,
                    current_players: row.get(6)?,
                    max_players: row.get(7)?,
                    ping_ms: row.get(8)?,
                    cpu_percent: row.get(9)?,
                    memory_mb: row.get(10)?,
                    last_heartbeat: row.get(11)?,
                })
            })?;
            let mut servers = Vec::new();
            for s in iter {
                servers.push(s?);
            }
            Ok(servers)
        })
        .await
    }

    async fn upsert_server(&self, server: &GameServerInstance) -> Result<(), StoreError> {
        let server = server.clone();
        self.run_blocking(move |conn| {
            conn.execute(
                "INSERT INTO game_servers (id, name, host, port, region, status, current_players, max_players, ping_ms, cpu_percent, memory_mb, last_heartbeat)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(id) DO UPDATE SET
                    status = excluded.status,
                    current_players = excluded.current_players,
                    cpu_percent = excluded.cpu_percent,
                    memory_mb = excluded.memory_mb,
                    last_heartbeat = excluded.last_heartbeat",
                params![
                    server.id,
                    server.name,
                    server.host,
                    server.port,
                    server.region,
                    server.status,
                    server.current_players,
                    server.max_players,
                    server.ping_ms,
                    server.cpu_percent,
                    server.memory_mb,
                    server.last_heartbeat
                ],
            )?;
            Ok(())
        })
        .await
    }

    async fn enqueue_ticket(&self, ticket: &MatchTicket) -> Result<(), StoreError> {
        let t = ticket.clone();
        self.run_blocking(move |conn| {
            conn.execute("DELETE FROM match_assignments WHERE account_id = ?1", params![t.account_id])?;
            conn.execute(
                "INSERT INTO matchmaking_tickets (account_id, ticket_id, callsign, mmr, preferred_region, party_size, queued_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(account_id) DO UPDATE SET
                    ticket_id = excluded.ticket_id,
                    mmr = excluded.mmr,
                    preferred_region = excluded.preferred_region,
                    party_size = excluded.party_size,
                    queued_at = excluded.queued_at",
                params![
                    t.account_id,
                    t.ticket_id,
                    t.callsign,
                    t.mmr,
                    t.preferred_region,
                    t.party_size,
                    t.queued_at
                ],
            )?;
            Ok(())
        })
        .await
    }

    async fn cancel_ticket(&self, account_id: &str) -> Result<bool, StoreError> {
        let account_id = account_id.to_string();
        self.run_blocking(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM matchmaking_tickets WHERE account_id = ?1",
                params![account_id],
            )?;
            Ok(deleted > 0)
        })
        .await
    }

    async fn get_queue_status(
        &self,
        account_id: &str,
    ) -> Result<(bool, u32, Option<MatchAssignment>), StoreError> {
        let account_id = account_id.to_string();
        self.run_blocking(move |conn| {
            let queued: Option<i64> = conn
                .query_row(
                    "SELECT queued_at FROM matchmaking_tickets WHERE account_id = ?1",
                    params![account_id],
                    |r| r.get(0),
                )
                .ok();

            if let Some(qt) = queued {
                let pos: i64 = conn.query_row(
                    "SELECT count(*) + 1 FROM matchmaking_tickets WHERE queued_at < ?1",
                    params![qt],
                    |r| r.get(0),
                )?;
                return Ok((true, pos as u32, None));
            }

            let assignment = conn.query_row(
                "SELECT match_id, region, server_host, server_port, lobby_id
                 FROM match_assignments WHERE account_id = ?1",
                params![account_id],
                |r| {
                    Ok(MatchAssignment {
                        match_id: r.get(0)?,
                        region: r.get(1)?,
                        server_host: r.get(2)?,
                        server_port: r.get::<_, u16>(3)?,
                        lobby_id: r.get(4)?,
                    })
                },
            );
            match assignment {
                Ok(a) => Ok((false, 0, Some(a))),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok((false, 0, None)),
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    async fn claim_and_form_matches(
        &self,
        max_players_per_lobby: usize,
        default_host: &str,
        default_port: u16,
    ) -> Result<Vec<FormedMatch>, StoreError> {
        let host = default_host.to_string();
        self.run_blocking(move |conn| {
            let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let mut tickets = Vec::new();
            {
                let mut stmt = tx.prepare(
                    "SELECT ticket_id, account_id, callsign, mmr, preferred_region, party_size, queued_at
                     FROM matchmaking_tickets ORDER BY preferred_region ASC, mmr ASC",
                )?;
                let iter = stmt.query_map([], |r| {
                    Ok(MatchTicket {
                        ticket_id: r.get(0)?,
                        account_id: r.get(1)?,
                        callsign: r.get(2)?,
                        mmr: r.get(3)?,
                        preferred_region: r.get(4)?,
                        party_size: r.get(5)?,
                        queued_at: r.get(6)?,
                    })
                })?;
                for t in iter {
                    tickets.push(t?);
                }
            }

            if tickets.len() < 2 {
                return Ok(Vec::new());
            }

            let current_time = chrono::Utc::now().timestamp();
            let mut regions: HashMap<String, Vec<MatchTicket>> = HashMap::new();
            for t in tickets {
                regions.entry(t.preferred_region.clone()).or_default().push(t);
            }

            let mut formed = Vec::new();
            for (region, mut r_tickets) in regions {
                r_tickets.sort_by_key(|t| t.mmr);
                while r_tickets.len() >= 2 {
                    let anchor = &r_tickets[0];
                    let wait_secs = (current_time - anchor.queued_at).max(0);
                    let mmr_window = 50 + (wait_secs / 5) * 15;
                    let max_allowed_mmr = anchor.mmr.saturating_add(mmr_window as i32);

                    let eligible_count = r_tickets
                        .iter()
                        .take(max_players_per_lobby)
                        .take_while(|t| t.mmr <= max_allowed_mmr)
                        .count();
                    if eligible_count < 2 {
                        break;
                    }

                    let players: Vec<MatchTicket> = r_tickets.drain(0..eligible_count).collect();
                    let match_id = format!("match-{}", uuid::Uuid::new_v4());
                    for p in &players {
                        tx.execute(
                            "DELETE FROM matchmaking_tickets WHERE account_id = ?1",
                            params![p.account_id],
                        )?;
                        tx.execute(
                            "INSERT INTO match_assignments (account_id, match_id, region, server_host, server_port, lobby_id, assigned_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)
                             ON CONFLICT(account_id) DO UPDATE SET
                                match_id = excluded.match_id,
                                region = excluded.region,
                                server_host = excluded.server_host,
                                server_port = excluded.server_port,
                                assigned_at = excluded.assigned_at",
                            params![p.account_id, match_id, region, host, default_port, current_time],
                        )?;
                    }
                    formed.push(FormedMatch {
                        match_id,
                        region: region.clone(),
                        players,
                    });
                }
            }
            tx.commit()?;
            Ok(formed)
        })
        .await
    }

    async fn submit_match_result(&self, result: &MatchResultPayload) -> Result<bool, StoreError> {
        let r = result.clone();
        self.run_blocking(move |conn| {
            let now = chrono::Utc::now().to_rfc3339();
            let inserted = conn.execute(
                "INSERT INTO match_results (match_id, region, winner_account_id, duration_secs, total_eliminations, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(match_id) DO NOTHING",
                params![
                    r.match_id,
                    r.region,
                    r.winner_account_id,
                    r.duration_secs,
                    r.total_eliminations,
                    now
                ],
            )?;
            Ok(inserted > 0)
        })
        .await
    }

    async fn register_account(
        &self,
        callsign: &str,
        password_hash: &str,
        faction: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<Account, StoreError> {
        let callsign = callsign.to_string();
        let password_hash = password_hash.to_string();
        let faction = faction.to_string();
        let hwid = hwid.to_string();
        let ip = ip.to_string();
        self.run_blocking(move |conn| {
            let new_id = uuid::Uuid::new_v4().to_string();
            let now = chrono::Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO accounts (id, callsign, password_hash, faction, hwid, ip_address, mmr, rank_tier, created_at, is_banned)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1000, 'Rookie', ?7, 0)",
                params![new_id, callsign, password_hash, faction, hwid, ip, now],
            )?;
            let loadout_id = uuid::Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO loadouts (id, account_id, primary_weapon, secondary_weapon, armor_suit, anomaly_detector, attachments_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    loadout_id,
                    new_id,
                    "AK-74M Tactical",
                    "Makarov PM Silenced",
                    "Sunrise Stalker Suit",
                    "Echo Anomaly Detector",
                    "{\"optic\": \"Holographic Sight\", \"magazine\": \"60-Round Dual Drum\", \"muzzle\": \"Tactical Suppressor\"}",
                    now
                ],
            )?;
            Ok(Account {
                id: new_id,
                callsign,
                faction,
                hwid,
                ip_address: ip,
                mmr: 1000,
                rank_tier: "Rookie".to_string(),
                created_at: now,
                is_banned: false,
                clan_id: None,
                clan_tag: None,
            })
        })
        .await
    }

    async fn authenticate_account(
        &self,
        callsign: &str,
    ) -> Result<Option<(Account, Option<String>)>, StoreError> {
        let cs = callsign.to_string();
        self.run_blocking(move |conn| {
            let res = conn.query_row(
                "SELECT a.id, a.callsign, a.faction, a.hwid, a.ip_address, a.mmr, a.rank_tier, a.created_at, a.is_banned, c.id, c.tag, a.password_hash
                 FROM accounts a
                 LEFT JOIN clan_members cm ON cm.account_id = a.id
                 LEFT JOIN clans c ON c.id = cm.clan_id
                 WHERE a.callsign = ?1",
                params![cs],
                |row| {
                    Ok((
                        Account {
                            id: row.get(0)?,
                            callsign: row.get(1)?,
                            faction: row.get(2)?,
                            hwid: row.get(3)?,
                            ip_address: row.get(4)?,
                            mmr: row.get(5)?,
                            rank_tier: row.get(6)?,
                            created_at: row.get(7)?,
                            is_banned: row.get::<_, i32>(8)? != 0,
                            clan_id: row.get(9)?,
                            clan_tag: row.get(10)?,
                        },
                        row.get::<_, Option<String>>(11)?,
                    ))
                },
            );
            match res {
                Ok(pair) => Ok(Some(pair)),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    async fn get_account_by_id(&self, account_id: &str) -> Result<Option<Account>, StoreError> {
        let id = account_id.to_string();
        self.run_blocking(move |conn| {
            let res = conn.query_row(
                "SELECT a.id, a.callsign, a.faction, a.hwid, a.ip_address, a.mmr, a.rank_tier, a.created_at, a.is_banned, c.id, c.tag
                 FROM accounts a
                 LEFT JOIN clan_members cm ON cm.account_id = a.id
                 LEFT JOIN clans c ON c.id = cm.clan_id
                 WHERE a.id = ?1",
                params![id],
                |row| {
                    Ok(Account {
                        id: row.get(0)?,
                        callsign: row.get(1)?,
                        faction: row.get(2)?,
                        hwid: row.get(3)?,
                        ip_address: row.get(4)?,
                        mmr: row.get(5)?,
                        rank_tier: row.get(6)?,
                        created_at: row.get(7)?,
                        is_banned: row.get::<_, i32>(8)? != 0,
                        clan_id: row.get(9)?,
                        clan_tag: row.get(10)?,
                    })
                },
            );
            match res {
                Ok(acc) => Ok(Some(acc)),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    async fn create_clan(
        &self,
        name: &str,
        tag: &str,
        owner_account_id: &str,
        faction: &str,
        server_host: &str,
        server_port: u16,
        server_region: &str,
        game_mode: &str,
        ed25519_pubkey: &str,
    ) -> Result<Clan, StoreError> {
        let name = name.to_string();
        let tag = tag.to_uppercase();
        let owner = owner_account_id.to_string();
        let faction = faction.to_string();
        let host = server_host.to_string();
        let region = server_region.to_string();
        let mode = game_mode.to_string();
        let pubkey = ed25519_pubkey.to_string();
        self.run_blocking(move |conn| {
            let clan_id = format!("clan-{}", uuid::Uuid::new_v4());
            let now = chrono::Utc::now().to_rfc3339();
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO clans (id, name, tag, owner_account_id, faction, server_host, server_port, server_region, game_mode, max_players, current_players, ping_ms, status, ed25519_pubkey, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 60, 0, 32, 'ONLINE', ?10, ?11)",
                params![clan_id, name, tag, owner, faction, host, server_port as i64, region, mode, pubkey, now],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO clan_members (account_id, clan_id, role, joined_at)
                 VALUES (?1, ?2, 'LEADER', ?3)",
                params![owner, clan_id, now],
            )?;
            tx.commit()?;
            Ok(Clan {
                id: clan_id,
                name,
                tag,
                owner_account_id: owner,
                faction,
                server_host: host,
                server_port,
                server_region: region,
                game_mode: mode,
                max_players: 60,
                current_players: 0,
                ping_ms: 32,
                status: "ONLINE".to_string(),
                ed25519_pubkey: pubkey,
                member_count: 1,
                created_at: now,
            })
        })
        .await
    }

    async fn list_clans(&self) -> Result<Vec<Clan>, StoreError> {
        self.run_blocking(|conn| {
            let mut stmt = conn.prepare(
                "SELECT c.id, c.name, c.tag, c.owner_account_id, c.faction, c.server_host, c.server_port,
                        c.server_region, c.game_mode, c.max_players, c.current_players, c.ping_ms, c.status,
                        c.ed25519_pubkey,
                        (SELECT COUNT(*) FROM clan_members cm WHERE cm.clan_id = c.id) AS member_count,
                        c.created_at
                 FROM clans c
                 ORDER BY c.current_players DESC, member_count DESC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(Clan {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    tag: row.get(2)?,
                    owner_account_id: row.get(3)?,
                    faction: row.get(4)?,
                    server_host: row.get(5)?,
                    server_port: row.get::<_, i64>(6)? as u16,
                    server_region: row.get(7)?,
                    game_mode: row.get(8)?,
                    max_players: row.get::<_, i64>(9)? as u32,
                    current_players: row.get::<_, i64>(10)? as u32,
                    ping_ms: row.get::<_, i64>(11)? as u32,
                    status: row.get(12)?,
                    ed25519_pubkey: row.get(13)?,
                    member_count: row.get::<_, i64>(14)? as u32,
                    created_at: row.get(15)?,
                })
            })?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
        .await
    }

    async fn join_clan(&self, clan_id: &str, account_id: &str) -> Result<Clan, StoreError> {
        let cid = clan_id.to_string();
        let aid = account_id.to_string();
        self.run_blocking(move |conn| {
            let now = chrono::Utc::now().to_rfc3339();
            conn.execute(
                "INSERT OR REPLACE INTO clan_members (account_id, clan_id, role, joined_at)
                 VALUES (?1, ?2, 'MEMBER', ?3)",
                params![aid, cid, now],
            )?;
            let clan = conn.query_row(
                "SELECT c.id, c.name, c.tag, c.owner_account_id, c.faction, c.server_host, c.server_port,
                        c.server_region, c.game_mode, c.max_players, c.current_players, c.ping_ms, c.status,
                        c.ed25519_pubkey,
                        (SELECT COUNT(*) FROM clan_members cm WHERE cm.clan_id = c.id) AS member_count,
                        c.created_at
                 FROM clans c WHERE c.id = ?1",
                params![cid],
                |row| {
                    Ok(Clan {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        tag: row.get(2)?,
                        owner_account_id: row.get(3)?,
                        faction: row.get(4)?,
                        server_host: row.get(5)?,
                        server_port: row.get::<_, i64>(6)? as u16,
                        server_region: row.get(7)?,
                        game_mode: row.get(8)?,
                        max_players: row.get::<_, i64>(9)? as u32,
                        current_players: row.get::<_, i64>(10)? as u32,
                        ping_ms: row.get::<_, i64>(11)? as u32,
                        status: row.get(12)?,
                        ed25519_pubkey: row.get(13)?,
                        member_count: row.get::<_, i64>(14)? as u32,
                        created_at: row.get(15)?,
                    })
                },
            )?;
            Ok(clan)
        })
        .await
    }

    async fn leave_clan(&self, account_id: &str) -> Result<bool, StoreError> {
        let aid = account_id.to_string();
        self.run_blocking(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM clan_members WHERE account_id = ?1",
                params![aid],
            )?;
            Ok(deleted > 0)
        })
        .await
    }

    async fn update_clan_server_heartbeat(
        &self,
        clan_id: &str,
        owner_account_id: &str,
        host: &str,
        port: u16,
        game_mode: &str,
        current_players: u32,
        max_players: u32,
    ) -> Result<Clan, StoreError> {
        let cid = clan_id.to_string();
        let owner = owner_account_id.to_string();
        let host = host.to_string();
        let mode = game_mode.to_string();
        self.run_blocking(move |conn| {
            let updated = conn.execute(
                "UPDATE clans
                 SET server_host = ?1, server_port = ?2, game_mode = ?3,
                     status = 'ONLINE', current_players = ?4, max_players = ?5
                 WHERE id = ?6 AND owner_account_id = ?7",
                params![host, port as i64, mode, current_players as i64, max_players as i64, cid, owner],
            )?;
            if updated == 0 {
                return Err(StoreError("Clan not found or not owned by caller".to_string()));
            }
            let clan = conn.query_row(
                "SELECT c.id, c.name, c.tag, c.owner_account_id, c.faction, c.server_host, c.server_port,
                        c.server_region, c.game_mode, c.max_players, c.current_players, c.ping_ms, c.status,
                        c.ed25519_pubkey,
                        (SELECT COUNT(*) FROM clan_members cm WHERE cm.clan_id = c.id) AS member_count,
                        c.created_at
                 FROM clans c WHERE c.id = ?1",
                params![cid],
                |row| {
                    Ok(Clan {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        tag: row.get(2)?,
                        owner_account_id: row.get(3)?,
                        faction: row.get(4)?,
                        server_host: row.get(5)?,
                        server_port: row.get::<_, i64>(6)? as u16,
                        server_region: row.get(7)?,
                        game_mode: row.get(8)?,
                        max_players: row.get::<_, i64>(9)? as u32,
                        current_players: row.get::<_, i64>(10)? as u32,
                        ping_ms: row.get::<_, i64>(11)? as u32,
                        status: row.get(12)?,
                        ed25519_pubkey: row.get(13)?,
                        member_count: row.get::<_, i64>(14)? as u32,
                        created_at: row.get(15)?,
                    })
                },
            )?;
            Ok(clan)
        })
        .await
    }

    async fn insert_anticheat_flag(
        &self,
        account_id: &str,
        lobby_id: u32,
        reason: &str,
        severity: &str,
        details: &str,
    ) -> Result<String, StoreError> {
        let id = format!("acf-{}", uuid::Uuid::new_v4());
        let acc = account_id.to_string();
        let reason = reason.to_string();
        let sev = severity.to_string();
        let det = details.to_string();
        let ret = id.clone();
        self.run_blocking(move |conn| {
            let now = chrono::Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO anticheat_flags (id, account_id, lobby_id, reason, severity, details, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, acc, lobby_id as i64, reason, sev, det, now],
            )?;
            Ok(ret)
        })
        .await
    }

    async fn get_anticheat_flags(&self, limit: u32) -> Result<Vec<AntiCheatFlag>, StoreError> {
        self.run_blocking(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, account_id, lobby_id, reason, severity, details, created_at
                 FROM anticheat_flags
                 ORDER BY created_at DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit as i64], |row| {
                Ok(AntiCheatFlag {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    lobby_id: row.get::<_, i64>(2)? as u32,
                    reason: row.get(3)?,
                    severity: row.get(4)?,
                    details: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
        .await
    }
}
