//! Encryption for the vault and for encrypted vault payloads inside backups.
//!
//! * Key derivation: **Argon2id** (memory-hard).
//! * Encryption: **XChaCha20-Poly1305** (AEAD, 192-bit random nonce).
//! * The PIN is never stored. Only the salt, KDF parameters, nonce and
//!   ciphertext are persisted — losing the PIN means the vault can never be
//!   decrypted again, by design.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Minimum number of digits in a vault PIN.
pub const MIN_PIN_DIGITS: usize = 9;
/// Maximum accepted PIN length (sanity bound).
pub const MAX_PIN_DIGITS: usize = 64;

/// Associated data binding ciphertexts to the vault use-case.
pub const VAULT_AAD: &[u8] = b"rustynotes:vault:v1";

/// Default Argon2id cost parameters (OWASP-style: 19 MiB, 2 passes, 1 lane).
pub const DEFAULT_M_COST_KIB: u32 = 19 * 1024;
pub const DEFAULT_T_COST: u32 = 2;
pub const DEFAULT_P_COST: u32 = 1;

/// Parameters of the key-derivation function, stored next to the ciphertext.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    /// Base64-encoded random salt.
    pub salt_b64: String,
    /// Memory cost in KiB.
    pub m_cost_kib: u32,
    /// Iterations.
    pub t_cost: u32,
    /// Parallelism lanes.
    pub p_cost: u32,
}

impl KdfParams {
    /// Generate fresh default parameters with a random 16-byte salt.
    pub fn generate() -> Result<Self> {
        Self::generate_with(DEFAULT_M_COST_KIB, DEFAULT_T_COST, DEFAULT_P_COST)
    }

    /// Generate parameters with explicit costs (used by tests with tiny costs).
    pub fn generate_with(m_cost_kib: u32, t_cost: u32, p_cost: u32) -> Result<Self> {
        let salt = random_bytes(16)?;
        Ok(Self {
            salt_b64: B64.encode(salt),
            m_cost_kib,
            t_cost,
            p_cost,
        })
    }

    fn salt(&self) -> Result<Vec<u8>> {
        B64.decode(&self.salt_b64)
            .map_err(|e| CoreError::Crypto(format!("invalid salt: {e}")))
    }
}

/// An encrypted payload together with everything needed to decrypt it (given
/// the PIN).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedBlob {
    /// Format version (currently 1).
    pub version: u8,
    pub kdf: KdfParams,
    /// Base64-encoded 24-byte XChaCha nonce.
    pub nonce_b64: String,
    /// Base64-encoded ciphertext (includes the Poly1305 tag).
    pub ciphertext_b64: String,
}

/// Fill `len` random bytes (used for salts, nonces and ids).
pub fn random_bytes(len: usize) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; len];
    getrandom::getrandom(&mut buf).map_err(|e| CoreError::Crypto(format!("rng failure: {e}")))?;
    Ok(buf)
}

/// Validate a vault PIN: ASCII digits only, between 9 and 64 digits.
pub fn validate_pin(pin: &str) -> Result<()> {
    if !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err(CoreError::InvalidInput("vault_pin_digits_only".to_string()));
    }
    if pin.len() < MIN_PIN_DIGITS {
        return Err(CoreError::InvalidInput("vault_pin_too_short".to_string()));
    }
    if pin.len() > MAX_PIN_DIGITS {
        return Err(CoreError::InvalidInput("vault_pin_too_long".to_string()));
    }
    Ok(())
}

/// Derive the 32-byte encryption key from the PIN using Argon2id.
pub fn derive_key(pin: &str, kdf: &KdfParams) -> Result<[u8; 32]> {
    let salt = kdf.salt()?;
    let params = Params::new(kdf.m_cost_kib, kdf.t_cost, kdf.p_cost, Some(32))
        .map_err(|e| CoreError::Crypto(format!("invalid KDF params: {e}")))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon
        .hash_password_into(pin.as_bytes(), &salt, &mut key)
        .map_err(|e| CoreError::Crypto(format!("key derivation failed: {e}")))?;
    Ok(key)
}

/// Encrypt `plaintext` with an already-derived 32-byte key (fresh nonce).
/// The `kdf` metadata is stored alongside so the PIN can re-derive the key.
pub fn encrypt_with_key(
    key: &[u8; 32],
    plaintext: &[u8],
    aad: &[u8],
    kdf: KdfParams,
) -> Result<EncryptedBlob> {
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|e| CoreError::Crypto(format!("cipher init failed: {e}")))?;
    let nonce_bytes = random_bytes(24)?;
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|e| CoreError::Crypto(format!("encryption failed: {e}")))?;
    Ok(EncryptedBlob {
        version: 1,
        kdf,
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: B64.encode(ciphertext),
    })
}

/// Encrypt `plaintext` with a key derived from `pin` using the given KDF
/// parameters.
pub fn encrypt_with_params(
    pin: &str,
    plaintext: &[u8],
    aad: &[u8],
    kdf: KdfParams,
) -> Result<EncryptedBlob> {
    let key = derive_key(pin, &kdf)?;
    encrypt_with_key(&key, plaintext, aad, kdf)
}

/// Encrypt `plaintext` with a key derived from `pin` using default KDF costs.
pub fn encrypt_with_pin(pin: &str, plaintext: &[u8], aad: &[u8]) -> Result<EncryptedBlob> {
    encrypt_with_params(pin, plaintext, aad, KdfParams::generate()?)
}

/// Decrypt `blob` with an already-derived 32-byte key.
pub fn decrypt_with_key(blob: &EncryptedBlob, key: &[u8; 32], aad: &[u8]) -> Result<Vec<u8>> {
    if blob.version != 1 {
        return Err(CoreError::Crypto("unsupported_vault_version".to_string()));
    }
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|e| CoreError::Crypto(format!("cipher init failed: {e}")))?;
    let nonce_bytes = B64
        .decode(&blob.nonce_b64)
        .map_err(|e| CoreError::Crypto(format!("invalid nonce: {e}")))?;
    if nonce_bytes.len() != 24 {
        return Err(CoreError::Crypto("invalid_nonce_length".to_string()));
    }
    let ciphertext = B64
        .decode(&blob.ciphertext_b64)
        .map_err(|e| CoreError::Crypto(format!("invalid ciphertext: {e}")))?;
    cipher
        .decrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: &ciphertext,
                aad,
            },
        )
        .map_err(|_| CoreError::Crypto("wrong_pin_or_corrupt".to_string()))
}

/// Decrypt `blob` with `pin`. Returns [`CoreError::Crypto`] with the message
/// `wrong_pin_or_corrupt` when the PIN is wrong or the data was tampered with.
pub fn decrypt_with_pin(blob: &EncryptedBlob, pin: &str, aad: &[u8]) -> Result<Vec<u8>> {
    if blob.version != 1 {
        return Err(CoreError::Crypto("unsupported_vault_version".to_string()));
    }
    let key = derive_key(pin, &blob.kdf)?;
    decrypt_with_key(blob, &key, aad)
}

/// Re-encrypt a blob with a new PIN (fresh salt and nonce).
pub fn reencrypt_with_pin(
    blob: &EncryptedBlob,
    old_pin: &str,
    new_pin: &str,
    aad: &[u8],
) -> Result<EncryptedBlob> {
    validate_pin(new_pin)?;
    let plaintext = decrypt_with_pin(blob, old_pin, aad)?;
    encrypt_with_pin(new_pin, &plaintext, aad)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cheap() -> KdfParams {
        KdfParams::generate_with(64, 1, 1).unwrap()
    }

    #[test]
    fn pin_validation_rules() {
        assert!(validate_pin("123456789").is_ok());
        assert!(validate_pin("123456789012345").is_ok());
        assert!(validate_pin("12345678").is_err());
        assert!(validate_pin("12345678a").is_err());
        assert!(validate_pin("١٢٣٤٥٦٧٨٩").is_err()); // Arabic-Indic digits rejected
        assert!(validate_pin("").is_err());
    }

    #[test]
    fn roundtrip_and_wrong_pin() {
        let kdf = cheap();
        let msg = b"\xD9\x85\xD8\xB1\xD8\xAD\xD8\xA8\xD8\xA7 vault secret payload";
        let blob = encrypt_with_params("123456789", msg, VAULT_AAD, kdf).unwrap();
        assert_eq!(blob.version, 1);

        let ok = decrypt_with_pin(&blob, "123456789", VAULT_AAD).unwrap();
        assert_eq!(ok, msg);

        let err = decrypt_with_pin(&blob, "123456780", VAULT_AAD).unwrap_err();
        assert!(matches!(err, CoreError::Crypto(m) if m == "wrong_pin_or_corrupt"));

        // Wrong associated data also fails.
        assert!(decrypt_with_pin(&blob, "123456789", b"other-aad").is_err());
    }

    #[test]
    fn tampering_is_detected() {
        let blob = encrypt_with_params("123456789", b"hello", VAULT_AAD, cheap()).unwrap();
        let mut bad = blob.clone();
        // Flip one byte of the ciphertext.
        let mut ct = B64.decode(&bad.ciphertext_b64).unwrap();
        ct[0] ^= 0x01;
        bad.ciphertext_b64 = B64.encode(ct);
        assert!(decrypt_with_pin(&bad, "123456789", VAULT_AAD).is_err());
    }

    #[test]
    fn reencrypt_uses_fresh_salt_and_nonce() {
        let blob = encrypt_with_params("111111111", b"data", VAULT_AAD, cheap()).unwrap();
        let blob2 = reencrypt_with_pin(&blob, "111111111", "222222222", VAULT_AAD).unwrap();
        assert_ne!(blob.kdf.salt_b64, blob2.kdf.salt_b64);
        assert_ne!(blob.nonce_b64, blob2.nonce_b64);
        assert!(decrypt_with_pin(&blob2, "111111111", VAULT_AAD).is_err());
        assert_eq!(
            decrypt_with_pin(&blob2, "222222222", VAULT_AAD).unwrap(),
            b"data"
        );
        // Short new PIN is rejected.
        assert!(reencrypt_with_pin(&blob, "111111111", "123", VAULT_AAD).is_err());
    }
}
