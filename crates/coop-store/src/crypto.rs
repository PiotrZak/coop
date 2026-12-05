//! AES-256-GCM for outbound adapter secrets at rest.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngCore;
use sha2::{Digest, Sha256};

const NONCE_LEN: usize = 12;

/// Derive a 32-byte AES key from `COOP_SECRETS_KEK` (any length; hashed).
pub fn kek_from_env() -> Result<[u8; 32]> {
    let raw = std::env::var("COOP_SECRETS_KEK")
        .context("COOP_SECRETS_KEK required when writing/reading encrypted agent secrets")?;
    if raw.trim().is_empty() {
        bail!("COOP_SECRETS_KEK must not be empty");
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&Sha256::digest(raw.as_bytes()));
    Ok(out)
}

/// Optional KEK: when unset, plaintext secrets are rejected for encrypt.
pub fn try_kek_from_env() -> Option<[u8; 32]> {
    kek_from_env().ok()
}

/// `v1:<b64(nonce||ciphertext)>`
pub fn encrypt(plaintext: &str, kek: &[u8; 32]) -> Result<String> {
    let cipher = Aes256Gcm::new_from_slice(kek).map_err(|e| anyhow!("AES key: {e}"))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| anyhow!("encrypt: {e}"))?;
    let mut packed = Vec::with_capacity(NONCE_LEN + ct.len());
    packed.extend_from_slice(&nonce_bytes);
    packed.extend_from_slice(&ct);
    Ok(format!("v1:{}", B64.encode(packed)))
}

pub fn decrypt(blob: &str, kek: &[u8; 32]) -> Result<String> {
    let rest = blob
        .strip_prefix("v1:")
        .ok_or_else(|| anyhow!("unsupported secret blob (expected v1:)"))?;
    let packed = B64.decode(rest).context("secret b64")?;
    if packed.len() <= NONCE_LEN {
        bail!("secret blob too short");
    }
    let (nonce_bytes, ct) = packed.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(kek).map_err(|e| anyhow!("AES key: {e}"))?;
    let nonce = Nonce::from_slice(nonce_bytes);
    let pt = cipher
        .decrypt(nonce, ct)
        .map_err(|_| anyhow!("decrypt failed (wrong COOP_SECRETS_KEK?)"))?;
    String::from_utf8(pt).context("secret utf8")
}

pub fn hash_api_key(key: &str) -> String {
    hex::encode(Sha256::digest(key.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let kek = Sha256::digest(b"test-kek");
        let mut key = [0u8; 32];
        key.copy_from_slice(&kek);
        let enc = encrypt("super-secret", &key).unwrap();
        assert!(enc.starts_with("v1:"));
        assert_eq!(decrypt(&enc, &key).unwrap(), "super-secret");
    }

    #[test]
    fn api_key_hash_stable() {
        assert_eq!(
            hash_api_key("agent-a-demo-key"),
            hash_api_key("agent-a-demo-key")
        );
        assert_ne!(hash_api_key("a"), hash_api_key("b"));
    }
}
