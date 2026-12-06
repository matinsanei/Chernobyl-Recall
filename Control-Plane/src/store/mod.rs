pub mod postgres;
pub mod sqlite;

use async_trait::async_trait;
use std::fmt;
use std::sync::Arc;

use crate::models::{
    Account, BanCheckResult, ChatMessagePayload, FormedMatch, GameServerInstance, Loadout,
    MatchAssignment, MatchResultPayload, MatchTicket,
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
