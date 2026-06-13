use std::fmt;
use std::str::FromStr;

use sha2::{Digest, Sha256};

use crate::errors::Error;

/// The size in bytes of a hash.
pub const HASH_SIZE: usize = 32;

/// Hash is a 32-byte hash, the equivalent of go-bt's `chainhash.Hash`.
///
/// The bytes are stored in little-endian (wire) order. The string
/// representation is the byte-reversed hex string, matching Bitcoin
/// convention and `chainhash.Hash.String()`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
#[repr(transparent)]
pub struct Hash(pub [u8; HASH_SIZE]);

impl Hash {
    /// The all-zero hash, the equivalent of Go's `chainhash.Hash{}`.
    pub const ZERO: Hash = Hash([0u8; HASH_SIZE]);

    /// Creates a Hash from a byte slice. Errors unless the slice is exactly
    /// 32 bytes, matching `chainhash.NewHash`.
    pub fn new(bytes: &[u8]) -> Result<Hash, Error> {
        if bytes.len() != HASH_SIZE {
            return Err(Error::InvalidHashLength(bytes.len()));
        }

        let mut h = [0u8; HASH_SIZE];
        h.copy_from_slice(bytes);

        Ok(Hash(h))
    }

    /// Creates a Hash from a hex string in display (byte-reversed) order,
    /// matching `chainhash.NewHashFromStr`.
    pub fn from_hex(s: &str) -> Result<Hash, Error> {
        if s.len() > HASH_SIZE * 2 {
            return Err(Error::InvalidHashString);
        }

        // Right-align odd-length strings with a leading zero, as
        // chainhash.NewHashFromStr does.
        let padded;
        let s = if s.len() % 2 != 0 {
            padded = format!("0{s}");
            &padded
        } else {
            s
        };

        let mut reversed = [0u8; HASH_SIZE];
        let byte_len = s.len() / 2;

        for i in 0..byte_len {
            let hi = hex_val(s.as_bytes()[i * 2])?;
            let lo = hex_val(s.as_bytes()[i * 2 + 1])?;
            // The hex string is big-endian; store right-aligned then reverse.
            reversed[HASH_SIZE - byte_len + i] = (hi << 4) | lo;
        }

        reversed.reverse();

        Ok(Hash(reversed))
    }

    /// Returns the hash as a byte slice in wire order.
    pub fn as_bytes(&self) -> &[u8; HASH_SIZE] {
        &self.0
    }

    /// Returns true if this hash equals the other, matching
    /// `chainhash.Hash.Equal` / `IsEqual`.
    pub fn equal(&self, other: &Hash) -> bool {
        self == other
    }

    /// Computes the double SHA256 of the input, matching `chainhash.DoubleHashH`.
    pub fn double_sha256(data: &[u8]) -> Hash {
        let first = Sha256::digest(data);
        let second = Sha256::digest(first);

        Hash(second.into())
    }

    /// Computes the single SHA256 of the input, matching `chainhash.HashH`.
    pub fn sha256(data: &[u8]) -> Hash {
        Hash(Sha256::digest(data).into())
    }
}

fn hex_val(c: u8) -> Result<u8, Error> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(Error::InvalidHashString),
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0.iter().rev() {
            write!(f, "{b:02x}")?;
        }

        Ok(())
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl FromStr for Hash {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Hash::from_hex(s)
    }
}

impl From<[u8; HASH_SIZE]> for Hash {
    fn from(b: [u8; HASH_SIZE]) -> Self {
        Hash(b)
    }
}

impl AsRef<[u8]> for Hash {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Hash {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Hash {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str> as serde::Deserialize>::deserialize(deserializer)?;

        Hash::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let s = "97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115";
        let h = Hash::from_hex(s).unwrap();

        assert_eq!(h.to_string(), s);
        // Wire order is the reverse of display order.
        assert_eq!(h.0[0], 0x15);
        assert_eq!(h.0[31], 0x97);
    }

    #[test]
    fn zero_hash() {
        assert_eq!(
            Hash::ZERO.to_string(),
            "0000000000000000000000000000000000000000000000000000000000000000"
        );
    }

    #[test]
    fn double_sha256_known_vector() {
        // double-SHA256 of empty input
        let h = Hash::double_sha256(b"");

        assert_eq!(
            h.to_string(),
            // displayed reversed
            "56944c5d3f98413ef45cf54545538103cc9f298e0575820ad3591376e2e0f65d"
        );
    }

    #[test]
    fn invalid_hex() {
        assert!(Hash::from_hex("zz").is_err());
        assert!(Hash::from_hex(&"0".repeat(65)).is_err());
    }
}
