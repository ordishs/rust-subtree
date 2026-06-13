//! The TxMap abstraction, the port of go-subtree's `TxMap` interface.
//! Rust's std HashMap is already a SwissTable (hashbrown), so the default
//! implementation matches go-tx-map's SwissMapUint64 in both behavior and
//! data-structure family.

use std::collections::HashMap;

use crate::errors::Result;
use crate::hash::Hash;

/// A map of transaction hashes to values, the equivalent of go-subtree's
/// `TxMap` interface.
pub trait TxMap {
    fn put(&mut self, hash: Hash, value: u64) -> Result<()>;
    fn get(&self, hash: &Hash) -> Option<u64>;
    fn exists(&self, hash: &Hash) -> bool;
    fn length(&self) -> usize;
    fn keys(&self) -> Vec<Hash>;
}

/// The default TxMap implementation backed by std's SwissTable HashMap,
/// the equivalent of go-tx-map's `SwissMapUint64`.
#[derive(Debug, Default, Clone)]
pub struct TxHashMap {
    map: HashMap<Hash, u64>,
}

impl TxHashMap {
    pub fn new() -> Self {
        TxHashMap::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        TxHashMap {
            map: HashMap::with_capacity(capacity),
        }
    }
}

impl TxMap for TxHashMap {
    fn put(&mut self, hash: Hash, value: u64) -> Result<()> {
        self.map.insert(hash, value);

        Ok(())
    }

    fn get(&self, hash: &Hash) -> Option<u64> {
        self.map.get(hash).copied()
    }

    fn exists(&self, hash: &Hash) -> bool {
        self.map.contains_key(hash)
    }

    fn length(&self) -> usize {
        self.map.len()
    }

    fn keys(&self) -> Vec<Hash> {
        self.map.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_get_exists_len_keys() {
        let mut m = TxHashMap::new();
        let h1 = Hash([1; 32]);
        let h2 = Hash([2; 32]);

        m.put(h1, 42).unwrap();

        assert_eq!(m.get(&h1), Some(42));
        assert_eq!(m.get(&h2), None);
        assert!(m.exists(&h1));
        assert!(!m.exists(&h2));
        assert_eq!(m.length(), 1);
        assert_eq!(m.keys(), vec![h1]);
    }
}
