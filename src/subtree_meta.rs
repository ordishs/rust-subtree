//! Subtree metadata, the port of go-subtree's subtree_meta.go: per-node
//! transaction inpoints keyed by node index.
//!
//! Where Go distinguishes "unset" (nil ParentTxHashes) from "set but empty",
//! Rust uses `Option<TxInpoints>`: `None` is unset, `Some(empty)` is a node
//! with no parents.

use std::io::{BufReader, Read};

use crate::errors::{Error, Result};
use crate::hash::{Hash, HASH_SIZE};
use crate::inpoints::{Inpoint, TxInpoints};
use crate::subtree::Subtree;
use crate::tx::{read_full, Tx};

/// Metadata for a subtree, the equivalent of `subtree.Meta`.
#[derive(Debug, Clone)]
pub struct SubtreeMeta<'a> {
    /// The subtree this meta is for.
    pub subtree: &'a Subtree,
    /// Per-node parent tx inpoints; the index matches the node index in the
    /// subtree. None = not yet set.
    pub tx_inpoints: Vec<Option<TxInpoints>>,

    /// The root hash read from (or written to) the serialized form.
    root_hash: Hash,
}

impl<'a> SubtreeMeta<'a> {
    /// Creates a new SubtreeMeta sized to the subtree's capacity, the
    /// equivalent of `NewSubtreeMeta`.
    pub fn new(subtree: &'a Subtree) -> SubtreeMeta<'a> {
        SubtreeMeta {
            subtree,
            tx_inpoints: vec![None; subtree.size()],
            root_hash: Hash::ZERO,
        }
    }

    /// Creates a new SubtreeMeta from a byte slice, the equivalent of
    /// `NewSubtreeMetaFromBytes`.
    pub fn from_bytes(subtree: &'a Subtree, data_bytes: &[u8]) -> Result<SubtreeMeta<'a>> {
        SubtreeMeta::from_reader(subtree, data_bytes)
    }

    /// Creates a new SubtreeMeta from a reader, the equivalent of
    /// `NewSubtreeMetaFromReader`.
    pub fn from_reader<R: Read>(subtree: &'a Subtree, reader: R) -> Result<SubtreeMeta<'a>> {
        let mut buf = BufReader::new(reader);

        let mut s = SubtreeMeta::new(subtree);

        // read the root hash
        let mut hash = [0u8; HASH_SIZE];
        read_full(&mut buf, &mut hash, "root hash")?;
        s.root_hash = Hash(hash);

        // read the number of tx inpoints
        let mut bytes4 = [0u8; 4];
        read_full(&mut buf, &mut bytes4, "number of parent tx hashes")?;
        let tx_inpoints_len = u32::from_le_bytes(bytes4) as usize;

        if tx_inpoints_len > s.tx_inpoints.len() {
            // Go would panic indexing past the pre-sized array.
            return Err(Error::IndexOutOfRange);
        }

        for i in 0..tx_inpoints_len {
            s.tx_inpoints[i] = Some(TxInpoints::from_reader(&mut buf)?);
        }

        Ok(s)
    }

    /// The root hash carried by the serialized form (set by deserialization
    /// and by serialize()).
    pub fn root_hash(&self) -> Hash {
        self.root_hash
    }

    /// Returns the unique parent transaction hashes for the node at the
    /// given index, the equivalent of `Meta.GetParentTxHashes`. An unset
    /// entry yields an empty slice (Go's zero value returns nil).
    pub fn get_parent_tx_hashes(&self, index: usize) -> Result<&[Hash]> {
        if index >= self.tx_inpoints.len() {
            return Err(Error::IndexOutOfRange);
        }

        Ok(self.tx_inpoints[index]
            .as_ref()
            .map(|p| p.get_parent_tx_hashes())
            .unwrap_or(&[]))
    }

    /// Returns the inpoints for the node at the given index, the equivalent
    /// of `Meta.GetTxInpoints`.
    pub fn get_tx_inpoints(&self, index: usize) -> Result<Vec<Inpoint>> {
        if index >= self.tx_inpoints.len() {
            return Err(Error::IndexOutOfRange);
        }

        Ok(self.tx_inpoints[index]
            .as_ref()
            .map(|p| p.get_tx_inpoints())
            .unwrap_or_default())
    }

    /// Sets the inpoints for the node matching the transaction's id, the
    /// equivalent of `SetTxInpointsFromTx`.
    pub fn set_tx_inpoints_from_tx(&mut self, tx: &Tx) -> Result<()> {
        let index = self
            .subtree
            .node_index(&tx.txid_chain_hash())
            .ok_or(Error::NodeNotFound)?;

        self.tx_inpoints[index] = Some(TxInpoints::from_tx(tx)?);

        Ok(())
    }

    /// Sets the inpoints at the specified index, the equivalent of
    /// `SetTxInpoints`.
    pub fn set_tx_inpoints(&mut self, idx: usize, tx_inpoints: TxInpoints) -> Result<()> {
        if idx >= self.tx_inpoints.len() {
            return Err(Error::IndexOutOfRange);
        }

        self.tx_inpoints[idx] = Some(tx_inpoints);

        Ok(())
    }

    /// Serializes the subtree meta, the equivalent of `Meta.Serialize`.
    ///
    /// Wire format: root hash (32) | inpoint count (u32 LE, = subtree
    /// length) | that many serialized TxInpoints.
    pub fn serialize(&mut self) -> Result<Vec<u8>> {
        // check the data in the subtree matches the meta: every non-zero
        // index up to the subtree length must have inpoints set
        let subtree_len = self.subtree.length();

        for i in 0..subtree_len {
            if i != 0 && self.tx_inpoints[i].is_none() {
                return Err(Error::CannotSerializeSubtreeNotSet);
            }
        }

        // Go dereferences a nil root hash for an empty subtree here.
        let root = self.subtree.root_hash().ok_or(Error::SubtreeNodesEmpty)?;
        self.root_hash = root;

        let mut buf = Vec::with_capacity(32 * 1024);

        buf.extend_from_slice(&root.0);

        let len32: u32 = subtree_len.try_into().map_err(|_| Error::Conversion)?;
        buf.extend_from_slice(&len32.to_le_bytes());

        let empty = TxInpoints::new();

        for i in 0..subtree_len {
            let inpoints = self.tx_inpoints[i].as_ref().unwrap_or(&empty);

            buf.extend_from_slice(&inpoints.serialize()?);
        }

        Ok(buf)
    }
}
