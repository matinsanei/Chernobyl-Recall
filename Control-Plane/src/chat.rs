use crate::models::ChatMessagePayload;
use crate::store::DynStore;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tracing::info;

#[derive(Clone)]
pub struct ChatHub {
    store: DynStore,
    channels: Arc<Mutex<HashMap<String, broadcast::Sender<ChatMessagePayload>>>>,
}

impl ChatHub {
    pub fn new(store: DynStore) -> Self {
        Self {
            store,
            channels: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn get_channel_key(channel_type: &str, channel_id: &str) -> String {
        format!("{}:{}", channel_type.to_uppercase(), channel_id)
    }

    pub fn subscribe(
        &self,
        channel_type: &str,
        channel_id: &str,
    ) -> broadcast::Receiver<ChatMessagePayload> {
        let mut channels = self.channels.lock().unwrap();
        let key = Self::get_channel_key(channel_type, channel_id);
        let tx = channels.entry(key).or_insert_with(|| {
            let (tx, _) = broadcast::channel(128);
            tx
        });
        tx.subscribe()
    }

    pub async fn broadcast_message(
        &self,
        channel_type: &str,
        channel_id: &str,
        sender_id: &str,
        callsign: &str,
        faction: &str,
        content: &str,
    ) -> Result<ChatMessagePayload, String> {
        if content.trim().is_empty() {
            return Err("Empty message rejected".to_string());
        }

        let payload = ChatMessagePayload {
            id: uuid::Uuid::new_v4().to_string(),
            channel_type: channel_type.to_string(),
            channel_id: channel_id.to_string(),
            sender_id: sender_id.to_string(),
            sender_callsign: callsign.to_string(),
            sender_faction: faction.to_string(),
            content: content.trim().to_string(),
            timestamp: chrono::Utc::now().to_rfc3339(),
        };

        self.store
            .save_chat_message(&payload)
            .await
            .map_err(|e| format!("Failed to store message: {e}"))?;

        let mut channels = self.channels.lock().unwrap();
        let key = Self::get_channel_key(channel_type, channel_id);
        if let Some(tx) = channels.get_mut(&key) {
            if tx.receiver_count() == 0 {
                channels.remove(&key);
            } else {
                let _ = tx.send(payload.clone());
            }
        }

        info!(
            "[CHAT] [{}:{}] {}: {}",
            channel_type, channel_id, callsign, payload.content
        );

        Ok(payload)
    }
}
