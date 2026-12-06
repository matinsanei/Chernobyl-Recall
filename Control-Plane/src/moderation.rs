use crate::models::BanCheckResult;
use crate::store::{DynStore, NewBan};
use tracing::{info, warn};

#[derive(Clone)]
pub struct ModerationEngine {
    store: DynStore,
}

impl ModerationEngine {
    pub fn new(store: DynStore) -> Self {
        Self { store }
    }

    pub async fn submit_report(
        &self,
        reporter_id: &str,
        reported_id: &str,
        reason: &str,
        details: &str,
        match_id: Option<&str>,
    ) -> Result<String, String> {
        let report_id = self
            .store
            .insert_report(reporter_id, reported_id, reason, details, match_id)
            .await
            .map_err(|e| format!("Failed to record player report: {e}"))?;

        info!(
            "[MODERATION] Report {} submitted against account {} for '{}'",
            report_id, reported_id, reason
        );
        Ok(report_id)
    }

    pub async fn check_client_authorization(
        &self,
        account_id: &str,
        hwid: &str,
        ip: &str,
    ) -> Result<BanCheckResult, String> {
        self.store
            .check_security_ban(account_id, hwid, ip)
            .await
            .map_err(|e| format!("Database security lookup failed: {e}"))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn apply_security_ban(
        &self,
        target_id: &str,
        hwid: Option<&str>,
        ip: Option<&str>,
        ban_type: &str,
        reason: &str,
        issued_by: &str,
        duration_hours: Option<i64>,
    ) -> Result<String, String> {
        warn!(
            "[SECURITY] Issuing {} ban for account {} by '{}'. Reason: {}",
            ban_type, target_id, issued_by, reason
        );

        self.store
            .insert_ban(NewBan {
                target_id,
                hwid,
                ip,
                ban_type,
                reason,
                issued_by,
                duration_hours,
            })
            .await
            .map_err(|e| format!("Failed to persist ban record: {e}"))
    }
}
