use rand::{TryRng, rngs::SysRng};
use sha2::{Digest, Sha256};

/// 32 random bytes from the OS: (lowercase hex for the client, SHA-256 for the database).
pub fn generate() -> (String, [u8; 32]) {
    let mut bytes = [0u8; 32];
    SysRng.try_fill_bytes(&mut bytes).expect("OS randomness");
    let hex = hex(&bytes);
    (hex, Sha256::digest(bytes).into())
}

/// SHA-256 of the token's 32 bytes, so either hex case gives the same digest; `None` unless `hex`
/// is exactly 64 hex characters.
pub fn hash(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0u8; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(Sha256::digest(bytes).into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_token_hashes_back() {
        let (hex, digest) = generate();
        assert_eq!(hex.len(), 64);
        assert_eq!(hash(&hex), Some(digest));
        assert_ne!(generate().0, hex);
    }

    #[test]
    fn hash_rejects_malformed_tokens() {
        assert_eq!(hash("abc"), None);
        assert_eq!(hash(&"g".repeat(64)), None);
        assert!(hash(&"a".repeat(64)).is_some());
    }

    #[test]
    fn upper_case_hex_hashes_like_lower_case() {
        let (hex, digest) = generate();
        assert_eq!(hash(&hex.to_uppercase()), Some(digest));
    }
}
