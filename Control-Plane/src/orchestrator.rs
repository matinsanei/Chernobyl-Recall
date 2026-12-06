use crate::models::GameServerInstance;
use crate::store::DynStore;
use tracing::{info, warn};

#[derive(Clone)]
pub struct ClusterOrchestrator {
    store: DynStore,
    base_port: u16,
}

impl ClusterOrchestrator {
    pub fn new(store: DynStore, base_port: u16) -> Self {
        Self { store, base_port }
    }

    pub async fn evaluate_autoscaling(&self, region: &str) -> Option<GameServerInstance> {
        let servers = self.store.get_servers().await.unwrap_or_default();
        let regional_servers: Vec<&GameServerInstance> = servers
            .iter()
            .filter(|s| s.region == region && s.status == "ONLINE")
            .collect();

        if regional_servers.is_empty() {
            info!(
                "[ORCHESTRATOR] Zero active servers in region {}. Triggering bootstrap.",
                region
            );
            return self.spawn_server_instance(region).await.ok();
        }

        let total_capacity: u32 = regional_servers.iter().map(|s| s.max_players).sum();
        if total_capacity == 0 {
            return self.spawn_server_instance(region).await.ok();
        }

        let total_players: u32 = regional_servers.iter().map(|s| s.current_players).sum();
        let utilization = (total_players as f32 / total_capacity as f32) * 100.0;

        if utilization >= 80.0 {
            info!(
                "[ORCHESTRATOR] Region {} utilization {:.1}% >= 80%. Scaling out.",
                region, utilization
            );
            self.spawn_server_instance(region).await.ok()
        } else {
            None
        }
    }

    pub async fn spawn_server_instance(&self, region: &str) -> Result<GameServerInstance, String> {
        let servers = self.store.get_servers().await.map_err(|e| e.to_string())?;
        let next_port = servers
            .iter()
            .map(|s| s.port)
            .max()
            .map(|p| p.saturating_add(1))
            .unwrap_or(self.base_port)
            .max(self.base_port);

        let id = format!(
            "srv-{}-{}",
            region.to_lowercase().replace('_', "-"),
            next_port
        );
        let name = format!("Dead Zone Dynamic Node #{}", next_port);
        let now = chrono::Utc::now().to_rfc3339();

        let new_instance = GameServerInstance {
            id: id.clone(),
            name,
            host: "127.0.0.1".to_string(),
            port: next_port,
            region: region.to_string(),
            status: "ONLINE".to_string(),
            current_players: 0,
            max_players: 300,
            ping_ms: 35,
            cpu_percent: 0.0,
            memory_mb: 0,
            last_heartbeat: now,
        };

        self.store
            .upsert_server(&new_instance)
            .await
            .map_err(|e| e.to_string())?;

        info!(
            "[ORCHESTRATOR] Registered dynamic game server {} on port {}",
            id, next_port
        );
        Ok(new_instance)
    }

    #[allow(dead_code)]
    pub async fn drain_server_instance(&self, server_id: &str) -> bool {
        let servers = self.store.get_servers().await.unwrap_or_default();
        if let Some(mut s) = servers.into_iter().find(|s| s.id == server_id) {
            s.status = "DRAINING".to_string();
            let _ = self.store.upsert_server(&s).await;
            true
        } else {
            warn!("[ORCHESTRATOR] Cannot drain {}: not found", server_id);
            false
        }
    }

    pub async fn get_cluster_snapshot(&self) -> Vec<GameServerInstance> {
        self.store.get_servers().await.unwrap_or_default()
    }
}
