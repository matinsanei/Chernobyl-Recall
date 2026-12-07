#![allow(dead_code)]
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub callsign: String,
    pub faction: String,
    pub hwid: String,
    pub ip_address: String,
    pub mmr: i32,
    pub rank_tier: String,
    pub created_at: String,
    pub is_banned: bool,
    #[serde(default)]
    pub clan_id: Option<String>,
    #[serde(default)]
    pub clan_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Loadout {
    pub id: String,
    pub account_id: String,
    pub primary_weapon: String,
    pub secondary_weapon: String,
    pub armor_suit: String,
    pub anomaly_detector: String,
    pub attachments_json: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameServerInstance {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub region: String,
    pub status: String, // "ONLINE", "ACTIVE_MATCH", "DRAINING", "OFFLINE"
    pub current_players: u32,
    pub max_players: u32,
    pub ping_ms: u32,
    pub cpu_percent: f32,
    pub memory_mb: u32,
    pub last_heartbeat: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchTicket {
    pub ticket_id: String,
    pub account_id: String,
    pub callsign: String,
    pub mmr: i32,
    pub preferred_region: String,
    pub party_size: u32,
    pub queued_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerReport {
    pub id: String,
    pub reporter_id: String,
    pub reported_id: String,
    pub reason: String, // "AIMBOT", "SPEEDHACK", "EXPLOIT", "HARASSMENT"
    pub details: String,
    pub match_id: Option<String>,
    pub timestamp: String,
    pub status: String, // "PENDING", "ACTIONED", "DISMISSED"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityBan {
    pub id: String,
    pub target_account_id: String,
    pub hwid: Option<String>,
    pub ip_address: Option<String>,
    pub ban_type: String, // "HARDWARE", "NETWORK", "ACCOUNT"
    pub reason: String,
    pub issued_by: String,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessagePayload {
    pub id: String,
    pub channel_type: String, // "GLOBAL", "FACTION", "SQUAD", "LOBBY"
    pub channel_id: String,
    pub sender_id: String,
    pub sender_callsign: String,
    pub sender_faction: String,
    pub content: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerScaleRequest {
    pub region: String,
    pub target_instances: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BanCheckResult {
    pub is_banned: bool,
    pub reason: Option<String>,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchAssignment {
    pub match_id: String,
    pub region: String,
    pub server_host: String,
    pub server_port: u16,
    pub lobby_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormedMatch {
    pub match_id: String,
    pub region: String,
    pub players: Vec<MatchTicket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchResultPayload {
    pub match_id: String,
    pub region: String,
    pub winner_account_id: Option<String>,
    pub duration_secs: u32,
    pub total_eliminations: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clan {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub owner_account_id: String,
    pub faction: String,
    pub server_host: String,
    pub server_port: u16,
    pub server_region: String,
    pub game_mode: String,
    pub max_players: u32,
    pub current_players: u32,
    pub ping_ms: u32,
    pub status: String,
    pub ed25519_pubkey: String,
    #[serde(default)]
    pub member_count: u32,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClanMember {
    pub clan_id: String,
    pub account_id: String,
    pub callsign: String,
    pub role: String,
    pub joined_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntiCheatFlag {
    pub id: String,
    pub account_id: String,
    pub lobby_id: u32,
    pub reason: String,
    pub severity: String,
    pub details: String,
    pub created_at: String,
}
