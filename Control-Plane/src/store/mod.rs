pub mod postgres;
pub mod sqlite;

use async_trait::async_trait;
use std::fmt;
use std::sync::Arc;

use crate::models::{
    Account, AntiCheatFlag, BanCheckResult, ChatMessagePayload, Clan, FormedMatch,
    GameServerInstance, Loadout, MatchAssignment, MatchResultPayload, MatchTicket,
};

#[derive(Debug)]
pub struct StoreError(pub String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<tokio_postgres::Error> for StoreError {
    fn from(e: tokio_postgres::Error) -> Self {
        Self(e.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct NewBan<'a> {
    pub target_id: &'a str,
    pub hwid: Option<&'a str>,
    pub ip: Option<&'a str>,
    pub ban_type: &'a str,
    pub reason: &'a str,
    pub issued_by: &'a str,
    pub duration_hours: Option<i64>,
}

#[async_trait]
pub trait ControlPlaneStore: Send + Sync {
    async fn ping(&self) -> Result<(), StoreError>;
    async fn checkpoint(&self) -> Result<(), StoreError>;

    async fn get_account_by_callsign(&self, callsign: &str) -> Result<Option<Account>, StoreError>;
    async fn get_or_create_account(
        &self,
        callsign: &str,
        faction: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<Account, StoreError>;

    async fn check_security_ban(
        &self,
        account_id: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<BanCheckResult, StoreError>;
    async fn insert_ban(&self, ban: NewBan<'_>) -> Result<String, StoreError>;

    async fn get_loadout(&self, account_id: &str) -> Result<Option<Loadout>, StoreError>;
    async fn update_loadout(
        &self,
        account_id: &str,
        primary: &str,
        secondary: &str,
        armor: &str,
        detector: &str,
        attachments: &str,
    ) -> Result<bool, StoreError>;

    async fn insert_report(
        &self,
        reporter: &str,
        reported: &str,
        reason: &str,
        details: &str,
        match_id: Option<&str>,
    ) -> Result<String, StoreError>;

    async fn save_chat_message(&self, msg: &ChatMessagePayload) -> Result<(), StoreError>;
    async fn get_recent_chat(
        &self,
        channel_type: &str,
        channel_id: &str,
        limit: u32,
    ) -> Result<Vec<ChatMessagePayload>, StoreError>;

    async fn get_servers(&self) -> Result<Vec<GameServerInstance>, StoreError>;
    async fn upsert_server(&self, server: &GameServerInstance) -> Result<(), StoreError>;

    // Stateless Matchmaking & Idempotent Match Results
    async fn enqueue_ticket(&self, ticket: &MatchTicket) -> Result<(), StoreError>;
    async fn cancel_ticket(&self, account_id: &str) -> Result<bool, StoreError>;
    async fn get_queue_status(
        &self,
        account_id: &str,
    ) -> Result<(bool, u32, Option<MatchAssignment>), StoreError>;
    async fn claim_and_form_matches(
        &self,
        max_players_per_lobby: usize,
        default_host: &str,
        default_port: u16,
    ) -> Result<Vec<FormedMatch>, StoreError>;

    /// Returns Ok(true) if newly recorded, Ok(false) if match_id was already recorded (idempotent).
    async fn submit_match_result(&self, result: &MatchResultPayload) -> Result<bool, StoreError>;

    // Auth, Clans (1 dedicated server per clan), & Anti-Cheat flags
    async fn register_account(
        &self,
        callsign: &str,
        password_hash: &str,
        faction: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<Account, StoreError>;
    async fn authenticate_account(
        &self,
        callsign: &str,
    ) -> Result<Option<(Account, Option<String>)>, StoreError>;
    async fn get_account_by_id(&self, account_id: &str) -> Result<Option<Account>, StoreError>;

    #[allow(clippy::too_many_arguments)]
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
    ) -> Result<Clan, StoreError>;
    async fn list_clans(&self) -> Result<Vec<Clan>, StoreError>;
    async fn join_clan(&self, clan_id: &str, account_id: &str) -> Result<Clan, StoreError>;
    async fn leave_clan(&self, account_id: &str) -> Result<bool, StoreError>;
    #[allow(clippy::too_many_arguments)]
    async fn update_clan_server_heartbeat(
        &self,
        clan_id: &str,
        owner_account_id: &str,
        host: &str,
        port: u16,
        game_mode: &str,
        current_players: u32,
        max_players: u32,
    ) -> Result<Clan, StoreError>;

    async fn insert_anticheat_flag(
        &self,
        account_id: &str,
        lobby_id: u32,
        reason: &str,
        severity: &str,
        details: &str,
    ) -> Result<String, StoreError>;
    async fn get_anticheat_flags(&self, limit: u32) -> Result<Vec<AntiCheatFlag>, StoreError>;
}

pub type DynStore = Arc<dyn ControlPlaneStore>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::sqlite::SqliteStore;

    async fn run_store_contract_tests(store: DynStore) {
        store.ping().await.expect("ping ok");

        // 1. Account & Loadout
        let acc = store
            .get_or_create_account("Strelok", "Loners", "hwid-1", "10.0.0.1")
            .await
            .expect("create account");
        let loadout = store
            .get_loadout(&acc.id)
            .await
            .expect("get loadout")
            .expect("loadout exists");
        assert_eq!(loadout.account_id, acc.id);
        assert!(store
            .update_loadout(&acc.id, "VSS", "PM", "SEVA", "Bear", "{}")
            .await
            .expect("update loadout"));
        assert!(!store
            .update_loadout("nonexistent-id", "VSS", "PM", "SEVA", "Bear", "{}")
            .await
            .expect("update missing loadout"));

        // 2. Ban enforcement & expiration
        let ban_id = store
            .insert_ban(NewBan {
                target_id: &acc.id,
                hwid: Some("hwid-1"),
                ip: Some("10.0.0.1"),
                ban_type: "HARDWARE",
                reason: "Test ban",
                issued_by: "admin",
                duration_hours: Some(24),
            })
            .await
            .expect("insert ban");
        assert!(!ban_id.is_empty());
        let check = store
            .check_security_ban(&acc.id, "hwid-1", "10.0.0.1")
            .await
            .expect("check ban");
        assert!(check.is_banned);

        // 3. Stateless Matchmaking
        let now = chrono::Utc::now().timestamp();
        for i in 1..=3 {
            store
                .enqueue_ticket(&MatchTicket {
                    ticket_id: format!("tkt-{i}"),
                    account_id: format!("acc-{i}"),
                    callsign: format!("Stalker-{i}"),
                    mmr: 1000 + (i * 10),
                    preferred_region: "EU_CENTRAL".to_string(),
                    party_size: 1,
                    queued_at: now,
                })
                .await
                .expect("enqueue");
        }
        assert!(store.cancel_ticket("acc-3").await.expect("cancel"));
        let formed = store
            .claim_and_form_matches(300, "127.0.0.1", 7777)
            .await
            .expect("claim");
        assert_eq!(formed.len(), 1);
        assert_eq!(formed[0].players.len(), 2);

        let (queued, _, assign) = store.get_queue_status("acc-1").await.expect("status");
        assert!(!queued);
        assert_eq!(assign.unwrap().match_id, formed[0].match_id);

        // 4. Idempotent match result submission
        let res = MatchResultPayload {
            match_id: formed[0].match_id.clone(),
            region: "EU_CENTRAL".to_string(),
            winner_account_id: Some("acc-1".to_string()),
            duration_secs: 300,
            total_eliminations: 12,
        };
        assert!(store.submit_match_result(&res).await.expect("first submit"));
        assert!(!store
            .submit_match_result(&res)
            .await
            .expect("duplicate submit is idempotent"));

        // 5. Auth registration & lookup
        let reg = store
            .register_account("Degtyarev", "$argon2id$hash", "Duty", "hwid-2", "10.0.0.2")
            .await
            .expect("register account");
        assert_eq!(reg.callsign, "Degtyarev");
        assert!(store
            .register_account("Degtyarev", "$argon2id$hash", "Duty", "hwid-2", "10.0.0.2")
            .await
            .is_err());
        let (auth_acc, hash) = store
            .authenticate_account("Degtyarev")
            .await
            .expect("auth lookup")
            .expect("account exists");
        assert_eq!(auth_acc.id, reg.id);
        assert_eq!(hash.as_deref(), Some("$argon2id$hash"));

        // 6. Clan CRUD + Dedicated Server Heartbeat
        let clan = store
            .create_clan(
                "Monolith Guard",
                "MONO",
                &reg.id,
                "Monolith",
                "192.168.1.50",
                7788,
                "EU_CENTRAL",
                "FIVEM_BR",
                "pubkey-placeholder",
            )
            .await
            .expect("create clan");
        assert_eq!(clan.tag, "MONO");
        assert_eq!(clan.member_count, 1);

        let reg_after = store
            .get_account_by_id(&reg.id)
            .await
            .expect("get account")
            .expect("exists");
        assert_eq!(reg_after.clan_id.as_deref(), Some(clan.id.as_str()));
        assert_eq!(reg_after.clan_tag.as_deref(), Some("MONO"));

        let recruit = store
            .register_account("Scar", "$argon2id$hash2", "Clear Sky", "hwid-3", "10.0.0.3")
            .await
            .expect("register recruit");
        let joined = store.join_clan(&clan.id, &recruit.id).await.expect("join");
        assert_eq!(joined.member_count, 2);
        let updated = store
            .update_clan_server_heartbeat(
                &clan.id,
                &reg.id,
                "192.168.1.50",
                7788,
                "FIVEM_BR",
                42,
                100,
            )
            .await
            .expect("heartbeat");
        assert_eq!(updated.status, "ONLINE");
        assert_eq!(updated.current_players, 42);
        assert!(store.leave_clan(&recruit.id).await.expect("leave"));

        let clans = store.list_clans().await.expect("list clans");
        assert_eq!(clans.len(), 1);
        assert_eq!(clans[0].member_count, 1);

        // 7. Anti-Cheat flag persistence
        let flag_id = store
            .insert_anticheat_flag(&reg.id, 1, "SPEEDHACK", "HIGH", "delta=99m/s")
            .await
            .expect("insert ac flag");
        assert!(!flag_id.is_empty());
        let flags = store.get_anticheat_flags(10).await.expect("get ac flags");
        assert_eq!(flags.len(), 1);
        assert_eq!(flags[0].reason, "SPEEDHACK");
    }

    #[tokio::test]
    async fn test_sqlite_store_contract() {
        let store: DynStore = Arc::new(SqliteStore::new(":memory:").expect("sqlite memory"));
        run_store_contract_tests(store).await;
    }

    #[tokio::test]
    async fn test_postgres_store_contract_when_configured() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            return;
        };
        if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
            return;
        }
        let store: DynStore = Arc::new(
            crate::store::postgres::PostgresStore::connect(&url)
                .await
                .expect("postgres connect"),
        );
        run_store_contract_tests(store).await;
    }
}
