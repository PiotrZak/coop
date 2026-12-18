//! AES-256-GCM for outbound adapter secrets + API-key hashing.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngCore;
use sha2::{Digest, Sha256};

const NONCE_LEN: usize = 12;

/// Derive a 32-byte AES key from arbitrary KEK material.
pub fn derive_kek(raw: &str) -> Result<[u8; 32]> {
    if raw.trim().is_empty() {
        bail!("secrets KEK must not be empty");
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&Sha256::digest(raw.as_bytes()));
    Ok(out)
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

/// Cryptographically random inbound API key (`coop_` + URL-safe base64, 32 bytes).
pub fn generate_api_key() -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("coop_{}", URL_SAFE_NO_PAD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let key = derive_kek("test-kek").unwrap();
        let enc = encrypt("super-secret", &key).unwrap();
        assert!(enc.starts_with("v1:"));
        assert_eq!(decrypt(&enc, &key).unwrap(), "super-secret");
    }

    #[test]
    fn api_key_hash_stable() {
        assert_eq!(
            hash_api_key("operator-demo-key"),
            hash_api_key("operator-demo-key")
        );
        assert_ne!(hash_api_key("a"), hash_api_key("b"));
    }

    #[test]
    fn generate_api_key_shape() {
        let k = generate_api_key();
        assert!(k.starts_with("coop_"));
        assert!(k.len() > 20);
        assert_ne!(generate_api_key(), generate_api_key());
    }
}
