//! Git object ids (SHA-1 or SHA-256), stored inline without allocation.

use std::fmt;
use std::str::FromStr;

/// A git object id. Supports both SHA-1 (20 bytes) and SHA-256 (32 bytes)
/// repositories, and is `Copy` so it can be used freely as a map key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Oid {
    bytes: [u8; 32],
    len: u8,
}

impl Oid {
    /// Pseudo id for "local uncommitted changes, not checked in to index"
    /// (gitk's `nullid`).
    pub const WORKTREE: Self = Self::pseudo(0);
    /// Pseudo id for "local changes checked in to index but not committed"
    /// (gitk's `nullid2`).
    pub const INDEX: Self = Self::pseudo(1);

    const fn pseudo(last: u8) -> Self {
        let mut bytes = [0u8; 32];
        bytes[19] = last;
        Self { bytes, len: 20 }
    }

    /// Parses a full 40 (SHA-1) or 64 (SHA-256) character hex string.
    #[must_use]
    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.as_bytes();
        if s.len() != 40 && s.len() != 64 {
            return None;
        }
        let mut bytes = [0u8; 32];
        for (i, pair) in s.as_chunks::<2>().0.iter().enumerate() {
            bytes[i] = (hex_val(pair[0])? << 4) | hex_val(pair[1])?;
        }
        Some(Self {
            bytes,
            len: (s.len() / 2) as u8,
        })
    }

    /// The raw bytes of the id.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }

    /// Full lowercase hex representation.
    #[must_use]
    pub fn to_hex(self) -> String {
        self.to_string()
    }

    /// The first `n` hex digits.
    #[must_use]
    pub fn short(&self, n: usize) -> String {
        let mut s = self.to_string();
        s.truncate(n);
        s
    }

    /// Whether this is one of the two pseudo commits representing local changes.
    #[must_use]
    pub fn is_local_changes(&self) -> bool {
        *self == Self::WORKTREE || *self == Self::INDEX
    }

    /// Whether the hex form of this id starts with `prefix` (case-insensitive).
    #[must_use]
    pub fn has_hex_prefix(&self, prefix: &str) -> bool {
        let hex = self.to_string();
        hex.len() >= prefix.len() && hex[..prefix.len()].eq_ignore_ascii_case(prefix)
    }
}

impl Default for Oid {
    /// The all-zero SHA-1 id.
    fn default() -> Self {
        Self::pseudo(0)
    }
}

const fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

impl fmt::Display for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.as_bytes() {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Oid({})", self.short(12))
    }
}

/// Error returned when parsing an [`Oid`] from a string fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid object id: {0:?}")]
pub struct ParseOidError(pub String);

impl FromStr for Oid {
    type Err = ParseOidError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_hex(s).ok_or_else(|| ParseOidError(s.to_owned()))
    }
}

/// Returns true if `s` looks like an (abbreviated) hex object id.
#[must_use]
pub fn looks_like_hex_id(s: &str, min_len: usize) -> bool {
    s.len() >= min_len && s.len() <= 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_sha1() {
        let hex = "c6a4a922bcf2b03af46e169abf9df622d577cac3";
        let oid: Oid = hex.parse().unwrap();
        assert_eq!(oid.to_hex(), hex);
        assert_eq!(oid.short(7), "c6a4a92");
        assert!(oid.has_hex_prefix("C6A4"));
        assert!(!oid.has_hex_prefix("c6a5"));
    }

    #[test]
    fn roundtrip_sha256() {
        let hex = "a".repeat(64);
        let oid = Oid::from_hex(&hex).unwrap();
        assert_eq!(oid.to_hex(), hex);
        assert_eq!(oid.as_bytes().len(), 32);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(Oid::from_hex("xyz").is_none());
        assert!(Oid::from_hex(&"g".repeat(40)).is_none());
        assert!(Oid::from_hex(&"a".repeat(41)).is_none());
    }

    #[test]
    fn pseudo_ids() {
        assert_eq!(Oid::WORKTREE.to_hex(), "0".repeat(40));
        assert_eq!(Oid::INDEX.to_hex(), format!("{}1", "0".repeat(39)));
        assert!(Oid::INDEX.is_local_changes());
    }
}
