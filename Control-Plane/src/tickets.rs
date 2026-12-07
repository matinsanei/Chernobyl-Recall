use base64::{
    engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL},
    Engine as _,
};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllocationTicket {
    pub ticket_id: String,
    pub match_id: String,
    pub account_id: String,
    pub lobby_id: u32,
    pub issued_at: i64,
    pub expires_at: i64,
    pub nonce: String,
    pub key_id: String,
    pub signature_b64: String,
}

impl AllocationTicket {
    pub fn canonical_payload(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            self.ticket_id,
            self.match_id,
            self.account_id,
            self.lobby_id,
            self.issued_at,
            self.expires_at,
            self.nonce,
            self.key_id
        )
    }
}

#[derive(Clone)]
pub struct TicketIssuer {
    key_id: String,
    signing_key: Arc<SigningKey>,
}

impl TicketIssuer {
    pub fn from_base64(key_id: impl Into<String>, private_key_b64: &str) -> Result<Self, String> {
        let bytes = B64
            .decode(private_key_b64.trim())
            .map_err(|e| format!("Invalid base64 private key: {e}"))?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_| "Ed25519 private key must be exactly 32 bytes".to_string())?;
        Ok(Self {
            key_id: key_id.into(),
            signing_key: Arc::new(SigningKey::from_bytes(&arr)),
        })
    }

    /// Generates an ephemeral Ed25519 keypair for standalone/dev mode when no secret is configured.
    pub fn generate_ephemeral() -> Self {
        let mut rng = rand::rngs::OsRng;
        let signing_key = SigningKey::generate(&mut rng);
        Self {
            key_id: "ephemeral-1".to_string(),
            signing_key: Arc::new(signing_key),
        }
    }

    pub fn public_key_b64(&self) -> String {
        B64.encode(self.signing_key.verifying_key().to_bytes())
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    pub fn issue(
        &self,
        match_id: &str,
        account_id: &str,
        lobby_id: u32,
        ttl_secs: i64,
    ) -> AllocationTicket {
        let now = chrono::Utc::now().timestamp();
        let mut ticket = AllocationTicket {
            ticket_id: format!("tkt-{}", Uuid::new_v4()),
            match_id: match_id.to_string(),
            account_id: account_id.to_string(),
            lobby_id,
            issued_at: now,
            expires_at: now + ttl_secs.max(10),
            nonce: Uuid::new_v4().simple().to_string(),
            key_id: self.key_id.clone(),
            signature_b64: String::new(),
        };
        let msg = ticket.canonical_payload();
        let sig: Signature = self.signing_key.sign(msg.as_bytes());
        ticket.signature_b64 = B64.encode(sig.to_bytes());
        ticket
    }

    pub fn issue_session(&self, account_id: &str, callsign: &str, ttl_secs: i64) -> String {
        let now = chrono::Utc::now().timestamp();
        let claims = SessionClaims {
            account_id: account_id.to_string(),
            callsign: callsign.to_string(),
            issued_at: now,
            expires_at: now + ttl_secs.max(60),
            key_id: self.key_id.clone(),
        };
        let payload_json = serde_json::to_vec(&claims).unwrap_or_default();
        let payload_b64 = B64URL.encode(payload_json);
        let sig: Signature = self.signing_key.sign(payload_b64.as_bytes());
        format!("{payload_b64}.{}", B64URL.encode(sig.to_bytes()))
    }

    pub fn verify_session(
        &self,
        token: &str,
        now_unix: i64,
    ) -> Result<SessionClaims, &'static str> {
        let (payload_b64, sig_b64) = token.trim().split_once('.').ok_or("INVALID_TOKEN_FORMAT")?;
        let sig_bytes = B64URL
            .decode(sig_b64)
            .map_err(|_| "INVALID_SIGNATURE_ENCODING")?;
        let sig_arr: [u8; 64] = sig_bytes
            .try_into()
            .map_err(|_| "INVALID_SIGNATURE_LENGTH")?;
        let sig = Signature::from_bytes(&sig_arr);
        self.signing_key
            .verifying_key()
            .verify(payload_b64.as_bytes(), &sig)
            .map_err(|_| "INVALID_SIGNATURE")?;
        let payload_bytes = B64URL
            .decode(payload_b64)
            .map_err(|_| "INVALID_PAYLOAD_ENCODING")?;
        let claims: SessionClaims =
            serde_json::from_slice(&payload_bytes).map_err(|_| "INVALID_CLAIMS")?;
        if claims.key_id != self.key_id {
            return Err("UNKNOWN_KEY_ID");
        }
        if now_unix > claims.expires_at {
            return Err("SESSION_EXPIRED");
        }
        Ok(claims)
    }

    pub fn issue_anticheat_attestation(
        &self,
        account_id: &str,
        client_hash: &str,
        integrity_ok: bool,
        ttl_secs: i64,
    ) -> AntiCheatAttestation {
        let now = chrono::Utc::now().timestamp();
        let mut att = AntiCheatAttestation {
            attestation_id: format!("ac-{}", Uuid::new_v4()),
            account_id: account_id.to_string(),
            client_hash: client_hash.to_string(),
            integrity_ok,
            issued_at: now,
            expires_at: now + ttl_secs.max(30),
            key_id: self.key_id.clone(),
            signature_b64: String::new(),
        };
        let sig: Signature = self.signing_key.sign(att.canonical_payload().as_bytes());
        att.signature_b64 = B64.encode(sig.to_bytes());
        att
    }

    pub fn verify_anticheat_attestation(
        &self,
        att: &AntiCheatAttestation,
        now_unix: i64,
    ) -> Result<(), &'static str> {
        if att.key_id != self.key_id {
            return Err("UNKNOWN_KEY_ID");
        }
        if now_unix > att.expires_at {
            return Err("ATTESTATION_EXPIRED");
        }
        let sig_bytes = B64
            .decode(att.signature_b64.trim())
            .map_err(|_| "INVALID_SIGNATURE_ENCODING")?;
        let sig_arr: [u8; 64] = sig_bytes
            .try_into()
            .map_err(|_| "INVALID_SIGNATURE_LENGTH")?;
        let sig = Signature::from_bytes(&sig_arr);
        self.signing_key
            .verifying_key()
            .verify(att.canonical_payload().as_bytes(), &sig)
            .map_err(|_| "INVALID_SIGNATURE")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionClaims {
    pub account_id: String,
    pub callsign: String,
    pub issued_at: i64,
    pub expires_at: i64,
    pub key_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AntiCheatAttestation {
    pub attestation_id: String,
    pub account_id: String,
    pub client_hash: String,
    pub integrity_ok: bool,
    pub issued_at: i64,
    pub expires_at: i64,
    pub key_id: String,
    pub signature_b64: String,
}

impl AntiCheatAttestation {
    pub fn canonical_payload(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}",
            self.attestation_id,
            self.account_id,
            self.client_hash,
            self.integrity_ok,
            self.issued_at,
            self.expires_at,
            self.key_id
        )
    }
}

#[derive(Clone)]
pub struct TicketVerifier {
    public_keys: Arc<HashMap<String, VerifyingKey>>,
    used_nonces: Arc<Mutex<HashSet<String>>>,
}

impl TicketVerifier {
    /// Parses `key_id:base64_pubkey,key_id2:base64_pubkey2` into a verifier holding only public keys.
    pub fn from_env_spec(spec: &str) -> Result<Self, String> {
        let mut keys = HashMap::new();
        for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (kid, b64) = part
                .split_once(':')
                .ok_or_else(|| format!("Invalid public key entry '{part}', expected key_id:b64"))?;
            let bytes = B64
                .decode(b64.trim())
                .map_err(|e| format!("Invalid base64 public key for '{kid}': {e}"))?;
            let arr: [u8; 32] = bytes
                .try_into()
                .map_err(|_| format!("Ed25519 public key for '{kid}' must be 32 bytes"))?;
            let vk = VerifyingKey::from_bytes(&arr)
                .map_err(|e| format!("Invalid Ed25519 public key for '{kid}': {e}"))?;
            keys.insert(kid.trim().to_string(), vk);
        }
        if keys.is_empty() {
            return Err("No Ed25519 public keys provided".to_string());
        }
        Ok(Self {
            public_keys: Arc::new(keys),
            used_nonces: Arc::new(Mutex::new(HashSet::new())),
        })
    }

    pub fn from_single_public_key(key_id: &str, pubkey_b64: &str) -> Result<Self, String> {
        Self::from_env_spec(&format!("{key_id}:{pubkey_b64}"))
    }

    /// Verifies signature, expiry, lobby_id, and enforces one-time replay protection per ticket/nonce.
    pub fn verify_and_consume(
        &self,
        ticket: &AllocationTicket,
        expected_lobby_id: u32,
        now_ts: i64,
    ) -> Result<(), &'static str> {
        if ticket.lobby_id != expected_lobby_id {
            return Err("LOBBY_MISMATCH");
        }
        if ticket.expires_at < now_ts {
            return Err("TICKET_EXPIRED");
        }
        if ticket.issued_at > now_ts + 30 {
            return Err("TICKET_FUTURE_TIMESTAMP");
        }

        let vk = self
            .public_keys
            .get(&ticket.key_id)
            .ok_or("UNKNOWN_KEY_ID")?;

        let sig_bytes = B64
            .decode(ticket.signature_b64.trim())
            .map_err(|_| "INVALID_SIGNATURE_ENCODING")?;
        let sig_arr: [u8; 64] = sig_bytes
            .try_into()
            .map_err(|_| "INVALID_SIGNATURE_LENGTH")?;
        let sig = Signature::from_bytes(&sig_arr);

        vk.verify(ticket.canonical_payload().as_bytes(), &sig)
            .map_err(|_| "INVALID_SIGNATURE")?;

        let replay_key = format!("{}:{}", ticket.ticket_id, ticket.nonce);
        let mut used = self.used_nonces.lock().unwrap();
        if used.contains(&replay_key) {
            return Err("TICKET_REPLAYED");
        }
        used.insert(replay_key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ed25519_ticket_sign_verify_and_replay() {
        let issuer = TicketIssuer::generate_ephemeral();
        let verifier =
            TicketVerifier::from_single_public_key(issuer.key_id(), &issuer.public_key_b64())
                .unwrap();

        let ticket = issuer.issue("match-123", "acc-456", 1, 120);
        let now = chrono::Utc::now().timestamp();

        assert_eq!(verifier.verify_and_consume(&ticket, 1, now), Ok(()));
        // Second use must be rejected as replay
        assert_eq!(
            verifier.verify_and_consume(&ticket, 1, now),
            Err("TICKET_REPLAYED")
        );
    }

    #[test]
    fn test_ed25519_ticket_rejects_tamper_and_expiry() {
        let issuer = TicketIssuer::generate_ephemeral();
        let verifier =
            TicketVerifier::from_single_public_key(issuer.key_id(), &issuer.public_key_b64())
                .unwrap();

        let mut tampered = issuer.issue("match-123", "acc-456", 1, 120);
        tampered.account_id = "acc-attacker".to_string();
        let now = chrono::Utc::now().timestamp();
        assert_eq!(
            verifier.verify_and_consume(&tampered, 1, now),
            Err("INVALID_SIGNATURE")
        );

        let expired = issuer.issue("match-123", "acc-456", 1, 10);
        assert_eq!(
            verifier.verify_and_consume(&expired, 1, expired.expires_at + 1),
            Err("TICKET_EXPIRED")
        );
    }

    #[test]
    fn test_session_token_issue_verify_and_expiry() {
        let issuer = TicketIssuer::generate_ephemeral();
        let token = issuer.issue_session("acc-1", "STALKER_01", 3600);
        let now = chrono::Utc::now().timestamp();
        let claims = issuer.verify_session(&token, now).unwrap();
        assert_eq!(claims.account_id, "acc-1");
        assert_eq!(claims.callsign, "STALKER_01");
        assert_eq!(
            issuer.verify_session(&token, claims.expires_at + 1),
            Err("SESSION_EXPIRED")
        );
        let tampered = format!("{token}x");
        assert!(issuer.verify_session(&tampered, now).is_err());
    }

    #[test]
    fn test_anticheat_attestation_sign_and_verify() {
        let issuer = TicketIssuer::generate_ephemeral();
        let att = issuer.issue_anticheat_attestation("acc-1", "sha256:abc", true, 300);
        let now = chrono::Utc::now().timestamp();
        assert_eq!(issuer.verify_anticheat_attestation(&att, now), Ok(()));
        let mut tampered = att.clone();
        tampered.integrity_ok = false;
        assert_eq!(
            issuer.verify_anticheat_attestation(&tampered, now),
            Err("INVALID_SIGNATURE")
        );
    }
}
