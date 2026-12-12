//! Hash an opaque bearer token and compare that hash with a stored digest.
//! This crate does not know what the token authorizes.

use sha2::{Digest, Sha256};

/// SHA-256 digest of an opaque token. Callers store this, not the token.
#[derive(Clone, Copy, Debug, Eq)]
pub struct TokenHash([u8; 32]);

impl TokenHash {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl PartialEq for TokenHash {
    fn eq(&self, other: &Self) -> bool {
        constant_time_eq(&self.0, &other.0)
    }
}

/// Digest of an opaque token.
pub fn hash(token: &[u8]) -> TokenHash {
    let mut hasher = Sha256::new();
    hasher.update(token);
    TokenHash(hasher.finalize().into())
}

/// Whether `token` is the secret that produced `stored`.
pub fn matches(stored: &TokenHash, token: &[u8]) -> bool {
    stored == &hash(token)
}

fn constant_time_eq(left: &[u8; 32], right: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_sha256_and_matches_only_the_same_token() {
        let token = b"opaque-token";
        let digest = hash(token);
        let mut hasher = Sha256::new();
        hasher.update(token);
        let expected: [u8; 32] = hasher.finalize().into();
        assert_eq!(digest.as_bytes(), &expected);
        assert!(matches(&digest, token));
        assert!(!matches(&digest, b"other-token"));
        assert_ne!(digest.as_bytes().as_slice(), token.as_slice());
    }

    #[test]
    fn equal_digests_match_and_a_changed_byte_does_not() {
        let digest = hash(b"same");
        assert_eq!(digest, TokenHash::from_bytes(*digest.as_bytes()));
        let mut other = *digest.as_bytes();
        other[0] ^= 0xff;
        assert_ne!(digest, TokenHash::from_bytes(other));
    }
}
