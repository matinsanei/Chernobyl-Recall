use crate::models::{FormedMatch, MatchAssignment, MatchTicket};
use crate::store::DynStore;
use tracing::info;

#[derive(Clone)]
pub struct Matchmaker {
    store: DynStore,
    max_players_per_lobby: usize,
    default_host: String,
    default_port: u16,
}

impl Matchmaker {
    pub fn new(
        store: DynStore,
        max_players_per_lobby: usize,
        default_host: String,
        default_port: u16,
    ) -> Self {
        Self {
            store,
            max_players_per_lobby,
            default_host,
            default_port,
        }
    }

    pub async fn enqueue_ticket(&self, ticket: MatchTicket) -> Result<String, String> {
        let id = ticket.ticket_id.clone();
        self.store
            .enqueue_ticket(&ticket)
            .await
            .map_err(|e| e.to_string())?;
        info!(
            "[MATCHMAKER] Enqueued ticket {} for account {}",
            id, ticket.account_id
        );
        Ok(id)
    }

    pub async fn cancel_ticket(&self, account_id: &str) -> Result<bool, String> {
        self.store
            .cancel_ticket(account_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_queue_status(
        &self,
        account_id: &str,
    ) -> Result<(bool, u32, Option<MatchAssignment>), String> {
        self.store
            .get_queue_status(account_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn process_queue(&self) -> Result<Vec<FormedMatch>, String> {
        let formed = self
            .store
            .claim_and_form_matches(
                self.max_players_per_lobby,
                &self.default_host,
                self.default_port,
            )
            .await
            .map_err(|e| e.to_string())?;

        for m in &formed {
            info!(
                "[MATCHMAKER] Formed stateless match {} in region {} ({} players)",
                m.match_id,
                m.region,
                m.players.len()
            );
        }
        Ok(formed)
    }
}
