//! Vault content model: everything inside the vault (notes + their media) is
//! serialized and encrypted as one blob with the user's PIN.

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::{Deserialize, Serialize};

use crate::crypto::{decrypt_with_pin, encrypt_with_pin, EncryptedBlob, VAULT_AAD};
use crate::error::{CoreError, Result};
use crate::model::{MediaRef, Note};

/// A media file stored inside the encrypted vault.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct VaultMedia {
    pub meta: MediaRef,
    /// Original file bytes, base64-encoded (encrypted as part of the vault).
    pub data_b64: String,
}

impl VaultMedia {
    pub fn bytes(&self) -> Result<Vec<u8>> {
        B64.decode(&self.data_b64)
            .map_err(|e| CoreError::Crypto(format!("invalid vault media: {e}")))
    }

    pub fn from_bytes(meta: MediaRef, bytes: &[u8]) -> Self {
        Self {
            meta,
            data_b64: B64.encode(bytes),
        }
    }
}

/// The decrypted content of the vault.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct VaultContent {
    #[serde(default)]
    pub notes: Vec<Note>,
    #[serde(default)]
    pub media: Vec<VaultMedia>,
}

impl VaultContent {
    /// Encrypt the vault content with a PIN (fresh salt + nonce).
    pub fn encrypt(&self, pin: &str) -> Result<EncryptedBlob> {
        let json = serde_json::to_vec(self)?;
        encrypt_with_pin(pin, &json, VAULT_AAD)
    }

    /// Decrypt vault content from a blob using the PIN.
    pub fn decrypt(blob: &EncryptedBlob, pin: &str) -> Result<Self> {
        let json = decrypt_with_pin(blob, pin, VAULT_AAD)?;
        let content: VaultContent = serde_json::from_slice(&json)
            .map_err(|_| CoreError::Crypto("vault_content_corrupt".to_string()))?;
        Ok(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MediaKind, Note};

    #[test]
    fn vault_content_roundtrip() {
        let mut n = Note::new(1, 0.0);
        n.id = "v1".into();
        n.title = "سري".into();
        n.body = "محتوى خاص".into();
        n.vault = true;
        let media = VaultMedia::from_bytes(
            MediaRef {
                hash: "abc".into(),
                ext: "png".into(),
                kind: MediaKind::Image,
                name: "secret.png".into(),
                size: 3,
                width: None,
                height: None,
                duration_ms: None,
                added_at: 0,
            },
            &[1, 2, 3],
        );
        let content = VaultContent {
            notes: vec![n],
            media: vec![media],
        };
        let json = serde_json::to_vec(&content).unwrap();
        assert!(String::from_utf8_lossy(&json).contains("abc"));
        // Serialized form must contain no plaintext note body.
        let enc = content.encrypt("123456789").unwrap();
        let raw_ct = B64.decode(&enc.ciphertext_b64).unwrap();
        assert!(!raw_ct.windows(4).any(|w| w == "سري".as_bytes()));
        let back = VaultContent::decrypt(&enc, "123456789").unwrap();
        assert_eq!(back, content);
        assert!(VaultContent::decrypt(&enc, "123456780").is_err());
    }
}
