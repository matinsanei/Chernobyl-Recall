use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio_postgres::{Client, NoTls};
use tracing::{error, info};

use super::{ControlPlaneStore, NewBan, StoreError};
use crate::models::{
    Account, BanCheckResult, ChatMessagePayload, FormedMatch, GameServerInstance, Loadout,
    MatchAssignment, MatchResultPayload, MatchTicket,
};

#[derive(Clone)]
pub struct PostgresStore {
    database_url: String,
    client: Arc<Mutex<Client>>,
}

impl PostgresStore {
    async fn connect_raw(database_url: &str) -> Result<Client, StoreError> {
        let (client, connection) = tokio_postgres::connect(database_url, NoTls).await?;
        tokio::spawn(async move {
            if let Err(e) = connection.await {
                error!("[STORE:POSTGRES] Connection error: {}", e);
            }
        });
        Ok(client)
    }

    pub async fn connect(database_url: &str) -> Result<Self, StoreError> {
        let client = Self::connect_raw(database_url).await?;
        let store = Self {
            database_url: database_url.to_string(),
            client: Arc::new(Mutex::new(client)),
        };
        store.migrate().await?;
        info!("[STORE:POSTGRES] Schema migrations applied successfully.");
        Ok(store)
    }

    async fn client(&self) -> Result<tokio::sync::MutexGuard<'_, Client>, StoreError> {
        let mut guard = self.client.lock().await;
        if guard.is_closed() {
            info!("[STORE:POSTGRES] Connection closed; reconnecting...");
            *guard = Self::connect_raw(&self.database_url).await?;
        }
        Ok(guard)
    }

    async fn migrate(&self) -> Result<(), StoreError> {
        let client = self.client.lock().await;
        client
            .batch_execute(
                "CREATE TABLE IF NOT EXISTS accounts (
                    id TEXT PRIMARY KEY,
                    callsign TEXT UNIQUE NOT NULL,
                    faction TEXT NOT NULL,
                    hwid TEXT NOT NULL,
                    ip_address TEXT NOT NULL,
                    mmr INTEGER NOT NULL DEFAULT 1000,
                    rank_tier TEXT NOT NULL DEFAULT 'Rookie',
                    created_at TEXT NOT NULL,
                    is_banned BOOLEAN NOT NULL DEFAULT FALSE
                );

                CREATE TABLE IF NOT EXISTS loadouts (
                    id TEXT PRIMARY KEY,
                    account_id TEXT UNIQUE NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                    primary_weapon TEXT NOT NULL,
                    secondary_weapon TEXT NOT NULL,
                    armor_suit TEXT NOT NULL,
                    anomaly_detector TEXT NOT NULL,
                    attachments_json TEXT NOT NULL DEFAULT '{}',
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS game_servers (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    host TEXT NOT NULL,
                    port INTEGER NOT NULL,
                    region TEXT NOT NULL,
                    status TEXT NOT NULL,
                    current_players INTEGER NOT NULL DEFAULT 0,
                    max_players INTEGER NOT NULL DEFAULT 300,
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
                    is_active BOOLEAN NOT NULL DEFAULT TRUE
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
                    queued_at BIGINT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS match_assignments (
                    account_id TEXT PRIMARY KEY,
                    match_id TEXT NOT NULL,
                    region TEXT NOT NULL,
                    server_host TEXT NOT NULL,
                    server_port INTEGER NOT NULL,
                    lobby_id INTEGER NOT NULL,
                    assigned_at BIGINT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS match_results (
                    match_id TEXT PRIMARY KEY,
                    region TEXT NOT NULL,
                    winner_account_id TEXT,
                    duration_secs INTEGER NOT NULL,
                    total_eliminations INTEGER NOT NULL,
                    recorded_at TEXT NOT NULL
                );

                CREATE INDEX IF NOT EXISTS idx_pg_chat_channel ON chat_messages(channel_type, channel_id, timestamp);
                CREATE INDEX IF NOT EXISTS idx_pg_bans_hwid ON bans(hwid, is_active);
                CREATE INDEX IF NOT EXISTS idx_pg_bans_ip ON bans(ip_address, is_active);
                CREATE INDEX IF NOT EXISTS idx_pg_servers_status ON game_servers(status, region);
                CREATE INDEX IF NOT EXISTS idx_pg_mm_region_mmr ON matchmaking_tickets(preferred_region, mmr, queued_at);",
            )
            .await?;
        Ok(())
    }
}

#[async_trait]
impl ControlPlaneStore for PostgresStore {
    async fn ping(&self) -> Result<(), StoreError> {
        let client = self.client().await?;
        client.query_one("SELECT 1", &[]).await?;
        Ok(())
    }

    async fn checkpoint(&self) -> Result<(), StoreError> {
        Ok(())
    }

    async fn get_account_by_callsign(&self, callsign: &str) -> Result<Option<Account>, StoreError> {
        let client = self.client().await?;
        let row = client
            .query_opt(
                "SELECT id, callsign, faction, hwid, ip_address, mmr, rank_tier, created_at, is_banned
                 FROM accounts WHERE callsign = $1",
                &[&callsign],
            )
            .await?;

        Ok(row.map(|r| Account {
            id: r.get(0),
            callsign: r.get(1),
            faction: r.get(2),
            hwid: r.get(3),
            ip_address: r.get(4),
            mmr: r.get(5),
            rank_tier: r.get(6),
            created_at: r.get(7),
            is_banned: r.get(8),
        }))
    }

    async fn get_or_create_account(
        &self,
        callsign: &str,
        faction: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<Account, StoreError> {
        if let Some(acc) = self.get_account_by_callsign(callsign).await? {
            return Ok(acc);
        }

        let client = self.client().await?;
        let new_id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        client
            .execute(
                "INSERT INTO accounts (id, callsign, faction, hwid, ip_address, mmr, rank_tier, created_at, is_banned)
                 VALUES ($1, $2, $3, $4, $5, 1000, 'Rookie', $6, FALSE)
                 ON CONFLICT (callsign) DO NOTHING",
                &[&new_id, &callsign, &faction, &hwid, &ip, &now],
            )
            .await?;

        let loadout_id = uuid::Uuid::new_v4().to_string();
        client
            .execute(
                "INSERT INTO loadouts (id, account_id, primary_weapon, secondary_weapon, armor_suit, anomaly_detector, attachments_json, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 ON CONFLICT (account_id) DO NOTHING",
                &[
                    &loadout_id,
                    &new_id,
                    &"AK-74M Tactical",
                    &"Makarov PM Silenced",
                    &"Sunrise Stalker Suit",
                    &"Echo Anomaly Detector",
                    &"{\"optic\": \"Holographic Sight\", \"magazine\": \"60-Round Dual Drum\", \"muzzle\": \"Tactical Suppressor\"}",
                    &now,
                ],
            )
            .await?;

        drop(client);
        self.get_account_by_callsign(callsign)
            .await?
            .ok_or_else(|| StoreError("Failed to fetch created account".to_string()))
    }

    async fn check_security_ban(
        &self,
        account_id: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<BanCheckResult, StoreError> {
        let client = self.client().await?;
        let now = chrono::Utc::now().to_rfc3339();
        let row = client
            .query_opt(
                "SELECT reason, expires_at FROM bans
                 WHERE is_active = TRUE
                   AND (expires_at IS NULL OR expires_at > $4)
                   AND (target_account_id = $1 OR hwid = $2 OR ip_address = $3)
                 ORDER BY created_at DESC LIMIT 1",
                &[&account_id, &hwid, &ip, &now],
            )
            .await?;

        Ok(match row {
            Some(r) => BanCheckResult {
                is_banned: true,
                reason: Some(r.get(0)),
                expires_at: r.get(1),
            },
            None => BanCheckResult {
                is_banned: false,
                reason: None,
                expires_at: None,
            },
        })
    }

    async fn insert_ban(&self, ban: NewBan<'_>) -> Result<String, StoreError> {
        let client = self.client().await?;
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now();
        let created_at = now.to_rfc3339();
        let expires_at = ban
            .duration_hours
            .map(|h| (now + chrono::Duration::hours(h)).to_rfc3339());

        client
            .execute(
                "INSERT INTO bans (id, target_account_id, hwid, ip_address, ban_type, reason, issued_by, expires_at, created_at, is_active)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, TRUE)",
                &[
                    &id,
                    &ban.target_id,
                    &ban.hwid,
                    &ban.ip,
                    &ban.ban_type,
                    &ban.reason,
                    &ban.issued_by,
                    &expires_at,
                    &created_at,
                ],
            )
            .await?;

        client
            .execute(
                "UPDATE accounts SET is_banned = TRUE WHERE id = $1",
                &[&ban.target_id],
            )
            .await?;

        Ok(id)
    }

    async fn get_loadout(&self, account_id: &str) -> Result<Option<Loadout>, StoreError> {
        let client = self.client().await?;
        let row = client
            .query_opt(
                "SELECT id, account_id, primary_weapon, secondary_weapon, armor_suit, anomaly_detector, attachments_json, updated_at
                 FROM loadouts WHERE account_id = $1",
                &[&account_id],
            )
            .await?;

        Ok(row.map(|r| Loadout {
            id: r.get(0),
            account_id: r.get(1),
            primary_weapon: r.get(2),
            secondary_weapon: r.get(3),
            armor_suit: r.get(4),
            anomaly_detector: r.get(5),
            attachments_json: r.get(6),
            updated_at: r.get(7),
        }))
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
        let client = self.client().await?;
        let now = chrono::Utc::now().to_rfc3339();
        let updated = client
            .execute(
                "UPDATE loadouts SET primary_weapon = $1, secondary_weapon = $2, armor_suit = $3, anomaly_detector = $4, attachments_json = $5, updated_at = $6
                 WHERE account_id = $7",
                &[&primary, &secondary, &armor, &detector, &attachments, &now, &account_id],
            )
            .await?;
        Ok(updated > 0)
    }

    async fn insert_report(
        &self,
        reporter: &str,
        reported: &str,
        reason: &str,
        details: &str,
        match_id: Option<&str>,
    ) -> Result<String, StoreError> {
        let client = self.client().await?;
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        client
            .execute(
                "INSERT INTO reports (id, reporter_id, reported_id, reason, details, match_id, timestamp, status)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'PENDING')",
                &[&id, &reporter, &reported, &reason, &details, &match_id, &now],
            )
            .await?;
        Ok(id)
    }

    async fn save_chat_message(&self, msg: &ChatMessagePayload) -> Result<(), StoreError> {
        let client = self.client().await?;
        client
            .execute(
                "INSERT INTO chat_messages (id, channel_type, channel_id, sender_id, sender_callsign, sender_faction, content, timestamp)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                &[
                    &msg.id,
                    &msg.channel_type,
                    &msg.channel_id,
                    &msg.sender_id,
                    &msg.sender_callsign,
                    &msg.sender_faction,
                    &msg.content,
                    &msg.timestamp,
                ],
            )
            .await?;
        Ok(())
    }

    async fn get_recent_chat(
        &self,
        channel_type: &str,
        channel_id: &str,
        limit: u32,
    ) -> Result<Vec<ChatMessagePayload>, StoreError> {
        let client = self.client().await?;
        let safe_limit = i64::from(limit.clamp(1, 200));
        let rows = client
            .query(
                "SELECT id, channel_type, channel_id, sender_id, sender_callsign, sender_faction, content, timestamp
                 FROM chat_messages
                 WHERE channel_type = $1 AND channel_id = $2
                 ORDER BY timestamp DESC LIMIT $3",
                &[&channel_type, &channel_id, &safe_limit],
            )
            .await?;

        let mut messages: Vec<ChatMessagePayload> = rows
            .into_iter()
            .map(|r| ChatMessagePayload {
                id: r.get(0),
                channel_type: r.get(1),
                channel_id: r.get(2),
                sender_id: r.get(3),
                sender_callsign: r.get(4),
                sender_faction: r.get(5),
                content: r.get(6),
                timestamp: r.get(7),
            })
            .collect();
        messages.reverse();
        Ok(messages)
    }

    async fn get_servers(&self) -> Result<Vec<GameServerInstance>, StoreError> {
        let client = self.client().await?;
        let rows = client
            .query(
                "SELECT id, name, host, port, region, status, current_players, max_players, ping_ms, cpu_percent, memory_mb, last_heartbeat
                 FROM game_servers ORDER BY ping_ms ASC",
                &[],
            )
            .await?;

        Ok(rows
            .into_iter()
            .map(|r| GameServerInstance {
                id: r.get(0),
                name: r.get(1),
                host: r.get(2),
                port: r.get::<_, i32>(3) as u16,
                region: r.get(4),
                status: r.get(5),
                current_players: r.get::<_, i32>(6) as u32,
                max_players: r.get::<_, i32>(7) as u32,
                ping_ms: r.get::<_, i32>(8) as u32,
                cpu_percent: r.get(9),
                memory_mb: r.get::<_, i32>(10) as u32,
                last_heartbeat: r.get(11),
            })
            .collect())
    }

    async fn upsert_server(&self, server: &GameServerInstance) -> Result<(), StoreError> {
        let client = self.client().await?;
        let port = i32::from(server.port);
        let cur = server.current_players as i32;
        let max = server.max_players as i32;
        let ping = server.ping_ms as i32;
        let mem = server.memory_mb as i32;
        client
            .execute(
                "INSERT INTO game_servers (id, name, host, port, region, status, current_players, max_players, ping_ms, cpu_percent, memory_mb, last_heartbeat)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
                 ON CONFLICT (id) DO UPDATE SET
                    status = EXCLUDED.status,
                    current_players = EXCLUDED.current_players,
                    cpu_percent = EXCLUDED.cpu_percent,
                    memory_mb = EXCLUDED.memory_mb,
                    last_heartbeat = EXCLUDED.last_heartbeat",
                &[
                    &server.id,
                    &server.name,
                    &server.host,
                    &port,
                    &server.region,
                    &server.status,
                    &cur,
                    &max,
                    &ping,
                    &server.cpu_percent,
                    &mem,
                    &server.last_heartbeat,
                ],
            )
            .await?;
        Ok(())
    }

    async fn enqueue_ticket(&self, ticket: &MatchTicket) -> Result<(), StoreError> {
        let client = self.client().await?;
        let party_size = ticket.party_size as i32;
        client
            .execute(
                "DELETE FROM match_assignments WHERE account_id = $1",
                &[&ticket.account_id],
            )
            .await?;
        client
            .execute(
                "INSERT INTO matchmaking_tickets (account_id, ticket_id, callsign, mmr, preferred_region, party_size, queued_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)
                 ON CONFLICT (account_id) DO UPDATE SET
                    ticket_id = EXCLUDED.ticket_id,
                    mmr = EXCLUDED.mmr,
                    preferred_region = EXCLUDED.preferred_region,
                    party_size = EXCLUDED.party_size,
                    queued_at = EXCLUDED.queued_at",
                &[
                    &ticket.account_id,
                    &ticket.ticket_id,
                    &ticket.callsign,
                    &ticket.mmr,
                    &ticket.preferred_region,
                    &party_size,
                    &ticket.queued_at,
                ],
            )
            .await?;
        Ok(())
    }

    async fn cancel_ticket(&self, account_id: &str) -> Result<bool, StoreError> {
        let client = self.client().await?;
        let deleted = client
            .execute(
                "DELETE FROM matchmaking_tickets WHERE account_id = $1",
                &[&account_id],
            )
            .await?;
        Ok(deleted > 0)
    }

    async fn get_queue_status(
        &self,
        account_id: &str,
    ) -> Result<(bool, u32, Option<MatchAssignment>), StoreError> {
        let client = self.client().await?;
        if let Some(row) = client
            .query_opt(
                "SELECT queued_at FROM matchmaking_tickets WHERE account_id = $1",
                &[&account_id],
            )
            .await?
        {
            let qt: i64 = row.get(0);
            let pos_row = client
                .query_one(
                    "SELECT count(*) + 1 FROM matchmaking_tickets WHERE queued_at < $1",
                    &[&qt],
                )
                .await?;
            let pos: i64 = pos_row.get(0);
            return Ok((true, pos as u32, None));
        }

        let assign = client
            .query_opt(
                "SELECT match_id, region, server_host, server_port, lobby_id
                 FROM match_assignments WHERE account_id = $1",
                &[&account_id],
            )
            .await?;

        Ok(match assign {
            Some(r) => (
                false,
                0,
                Some(MatchAssignment {
                    match_id: r.get(0),
                    region: r.get(1),
                    server_host: r.get(2),
                    server_port: r.get::<_, i32>(3) as u16,
                    lobby_id: r.get::<_, i32>(4) as u32,
                }),
            ),
            None => (false, 0, None),
        })
    }

    async fn claim_and_form_matches(
        &self,
        max_players_per_lobby: usize,
        default_host: &str,
        default_port: u16,
    ) -> Result<Vec<FormedMatch>, StoreError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        // Use FOR UPDATE SKIP LOCKED so concurrent stateless master replicas never double-match
        let rows = tx
            .query(
                "SELECT ticket_id, account_id, callsign, mmr, preferred_region, party_size, queued_at
                 FROM matchmaking_tickets
                 ORDER BY preferred_region ASC, mmr ASC
                 FOR UPDATE SKIP LOCKED",
                &[],
            )
            .await?;

        if rows.len() < 2 {
            tx.commit().await?;
            return Ok(Vec::new());
        }

        let current_time = chrono::Utc::now().timestamp();
        let mut regions: HashMap<String, Vec<MatchTicket>> = HashMap::new();
        for r in rows {
            let t = MatchTicket {
                ticket_id: r.get(0),
                account_id: r.get(1),
                callsign: r.get(2),
                mmr: r.get(3),
                preferred_region: r.get(4),
                party_size: r.get::<_, i32>(5) as u32,
                queued_at: r.get(6),
            };
            regions
                .entry(t.preferred_region.clone())
                .or_default()
                .push(t);
        }

        let mut formed = Vec::new();
        let port_i32 = i32::from(default_port);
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
                        "DELETE FROM matchmaking_tickets WHERE account_id = $1",
                        &[&p.account_id],
                    )
                    .await?;
                    tx.execute(
                        "INSERT INTO match_assignments (account_id, match_id, region, server_host, server_port, lobby_id, assigned_at)
                         VALUES ($1, $2, $3, $4, $5, 1, $6)
                         ON CONFLICT (account_id) DO UPDATE SET
                            match_id = EXCLUDED.match_id,
                            region = EXCLUDED.region,
                            server_host = EXCLUDED.server_host,
                            server_port = EXCLUDED.server_port,
                            assigned_at = EXCLUDED.assigned_at",
                        &[
                            &p.account_id,
                            &match_id,
                            &region,
                            &default_host,
                            &port_i32,
                            &current_time,
                        ],
                    )
                    .await?;
                }
                formed.push(FormedMatch {
                    match_id,
                    region: region.clone(),
                    players,
                });
            }
        }
        tx.commit().await?;
        Ok(formed)
    }

    async fn submit_match_result(&self, result: &MatchResultPayload) -> Result<bool, StoreError> {
        let client = self.client().await?;
        let now = chrono::Utc::now().to_rfc3339();
        let dur = result.duration_secs as i32;
        let elims = result.total_eliminations as i32;
        let inserted = client
            .execute(
                "INSERT INTO match_results (match_id, region, winner_account_id, duration_secs, total_eliminations, recorded_at)
                 VALUES ($1, $2, $3, $4, $5, $6)
                 ON CONFLICT (match_id) DO NOTHING",
                &[
                    &result.match_id,
                    &result.region,
                    &result.winner_account_id,
                    &dur,
                    &elims,
                    &now,
                ],
            )
            .await?;
        Ok(inserted > 0)
    }
}
