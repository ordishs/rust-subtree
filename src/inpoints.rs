//! Transaction inpoints, the port of go-subtree's inpoints.go, including the
//! packed count-prefixed vout layout and its wire format.

use std::io::Read;

use crate::errors::{Error, Result};
use crate::hash::{Hash, HASH_SIZE};
use crate::tx::{read_full, Input, Tx};

/// An input point in a transaction: a parent transaction hash and a vout
/// index. The equivalent of `Inpoint`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct Inpoint {
    pub hash: Hash,
    pub index: u32,
}

/// A collection of transaction inpoints — the deduplicated parent
/// transaction hashes referenced by a transaction's inputs and the vout
/// indexes consumed at each parent. The equivalent of `TxInpoints`.
///
/// The vout indexes are stored in a single packed allocation: for each
/// parent in `parent_tx_hashes` order, one count word followed by that many
/// vout-value words, concatenated. The layout matches the wire format
/// produced by `serialize`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TxInpoints {
    /// The deduplicated parent transaction hashes referenced by this
    /// transaction's inputs.
    pub parent_tx_hashes: Vec<Hash>,

    /// Per-parent vout indexes in the count-prefixed packed layout:
    /// `[c_0, v_0_0, ..., v_0_(c_0-1), c_1, v_1_0, ...]`.
    vout_idxs: Vec<u32>,

    /// Tracks which subtree this transaction belongs to in the subtree
    /// processor. 0 = unassigned, 1..N+1 = index+1 in chained subtrees.
    /// Runtime-only — not serialized.
    pub subtree_index: i16,
}

impl TxInpoints {
    /// Creates an empty TxInpoints, the equivalent of `NewTxInpoints`.
    pub fn new() -> TxInpoints {
        TxInpoints::default()
    }

    /// Creates a TxInpoints from a transaction, the equivalent of
    /// `NewTxInpointsFromTx`. Buffers are sized so construction never
    /// reallocates.
    pub fn from_tx(tx: &Tx) -> Result<TxInpoints> {
        Ok(Self::new_sized_from_inputs(&tx.inputs))
    }

    /// Creates a TxInpoints from a slice of transaction inputs, the
    /// equivalent of `NewTxInpointsFromInputs`.
    pub fn from_inputs(inputs: &[Input]) -> Result<TxInpoints> {
        Ok(Self::new_sized_from_inputs(inputs))
    }

    /// Builds a TxInpoints directly from the packed representation without
    /// validation, the equivalent of `NewTxInpointsFromPacked` (Rust takes
    /// ownership rather than aliasing).
    ///
    /// The caller must guarantee `vout_idxs` is in the count-prefixed packed
    /// layout with total length `parents.len() + sum(count_i)`. Malformed
    /// input is not detected here; accessors will return garbage or panic.
    pub fn from_packed(parents: Vec<Hash>, vout_idxs: Vec<u32>) -> TxInpoints {
        TxInpoints {
            parent_tx_hashes: parents,
            vout_idxs,
            subtree_index: 0,
        }
    }

    /// Creates a TxInpoints from a byte slice, the equivalent of
    /// `NewTxInpointsFromBytes`.
    pub fn from_bytes(data: &[u8]) -> Result<TxInpoints> {
        Self::from_reader(data)
    }

    /// Creates a TxInpoints from a reader, the equivalent of
    /// `NewTxInpointsFromReader`.
    pub fn from_reader<R: Read>(mut buf: R) -> Result<TxInpoints> {
        let mut p = TxInpoints::default();
        p.deserialize_from_reader(&mut buf)?;

        Ok(p)
    }

    /// Returns the unique parent tx hashes, the equivalent of
    /// `GetParentTxHashes`.
    pub fn get_parent_tx_hashes(&self) -> &[Hash] {
        &self.parent_tx_hashes
    }

    /// Returns the parent transaction hash at the specified index, the
    /// equivalent of `GetParentTxHashAtIndex`.
    pub fn get_parent_tx_hash_at_index(&self, index: usize) -> Result<Hash> {
        if index >= self.parent_tx_hashes.len() {
            return Err(Error::IndexOutOfRange);
        }

        Ok(self.parent_tx_hashes[index])
    }

    /// Returns the inpoints as a flat (hash, vout) list in parent-then-vout
    /// order, the equivalent of `GetTxInpoints`.
    pub fn get_tx_inpoints(&self) -> Vec<Inpoint> {
        let mut inpoints = Vec::with_capacity(self.nr_inputs());

        let mut pos = 0usize;

        for hash in &self.parent_tx_hashes {
            let count = self.vout_idxs[pos] as usize;

            for k in 1..=count {
                inpoints.push(Inpoint {
                    hash: *hash,
                    index: self.vout_idxs[pos + k],
                });
            }

            pos += 1 + count;
        }

        inpoints
    }

    /// Returns the vout indexes for the parent at the specified index, the
    /// equivalent of `GetParentVoutsAtIndex`. The returned slice borrows the
    /// internal storage.
    pub fn get_parent_vouts_at_index(&self, index: usize) -> Result<&[u32]> {
        if index >= self.parent_tx_hashes.len() {
            return Err(Error::IndexOutOfRange);
        }

        Ok(self.vout_slice_for_parent(index))
    }

    /// Serializes the TxInpoints, the equivalent of `Serialize`.
    ///
    /// Wire format (all integers little-endian): parent count (u32) |
    /// parent hashes (32 each) | packed vout words (u32 each, exactly the
    /// internal layout).
    pub fn serialize(&self) -> Result<Vec<u8>> {
        let parent_count = self.parent_tx_hashes.len();

        // Layout invariant: when parent_count > 0 vout_idxs must hold at
        // least the count words; an empty TxInpoints must have no vout data.
        if (parent_count == 0 && !self.vout_idxs.is_empty())
            || (parent_count > 0 && self.vout_idxs.len() < parent_count)
        {
            return Err(Error::ParentTxHashesMismatch);
        }

        let mut buf =
            Vec::with_capacity(4 + parent_count * 32 + self.vout_idxs.len() * 4);

        buf.extend_from_slice(&len32(&self.parent_tx_hashes).to_le_bytes());

        for hash in &self.parent_tx_hashes {
            buf.extend_from_slice(&hash.0);
        }

        for v in &self.vout_idxs {
            buf.extend_from_slice(&v.to_le_bytes());
        }

        Ok(buf)
    }

    /// Walks to the vout slice (without copying) for the i-th parent.
    fn vout_slice_for_parent(&self, i: usize) -> &[u32] {
        let mut pos = 0usize;

        for _ in 0..i {
            // skip one count word + count vout words
            pos += 1 + self.vout_idxs[pos] as usize;
        }

        let count = self.vout_idxs[pos] as usize;

        &self.vout_idxs[pos + 1..pos + 1 + count]
    }

    /// The total number of tx inputs represented across all parents.
    fn nr_inputs(&self) -> usize {
        let parent_count = self.parent_tx_hashes.len();
        if parent_count == 0 {
            return 0;
        }

        self.vout_idxs.len() - parent_count
    }

    /// Records a single (parent hash, vout) into the packed layout,
    /// deduplicating repeated parent hashes. The equivalent of
    /// `appendInput`.
    fn append_input(&mut self, hash: Hash, vout: u32) {
        let idx = self.parent_tx_hashes.iter().position(|h| *h == hash);

        let idx = match idx {
            None => {
                self.parent_tx_hashes.push(hash);
                self.vout_idxs.push(1);
                self.vout_idxs.push(vout);

                return;
            }
            Some(idx) => idx,
        };

        // Walk to the count word for parent idx.
        let mut pos = 0usize;
        for _ in 0..idx {
            pos += 1 + self.vout_idxs[pos] as usize;
        }

        let count = self.vout_idxs[pos];
        let insert_at = pos + 1 + count as usize;

        self.vout_idxs.insert(insert_at, vout);
        self.vout_idxs[pos] = count + 1;
    }

    /// Reads the TxInpoints wire data, the equivalent of
    /// `deserializeFromReader`.
    fn deserialize_from_reader<R: Read>(&mut self, buf: &mut R) -> Result<()> {
        let mut bytes4 = [0u8; 4];

        read_full(buf, &mut bytes4, "number of parent inpoints")?;
        let parent_count = u32::from_le_bytes(bytes4) as usize;

        if parent_count == 0 {
            return Ok(());
        }

        let mut parents = Vec::with_capacity(parent_count.min(1 << 20));
        let mut hash = [0u8; HASH_SIZE];

        for _ in 0..parent_count {
            read_full(buf, &mut hash, "parent tx hash")?;
            parents.push(Hash(hash));
        }

        self.parent_tx_hashes = parents;

        // Pre-size assuming 1 vout per parent (the common case).
        self.vout_idxs = Vec::with_capacity((parent_count * 2).min(1 << 21));

        for _ in 0..parent_count {
            read_full(buf, &mut bytes4, "number of parent indexes")?;
            let count = u32::from_le_bytes(bytes4);
            self.vout_idxs.push(count);

            for _ in 0..count {
                read_full(buf, &mut bytes4, "parent index")?;
                self.vout_idxs.push(u32::from_le_bytes(bytes4));
            }
        }

        Ok(())
    }

    /// Builds a TxInpoints with buffers sized to the input count, the
    /// equivalent of `newSizedFromInputs`.
    fn new_sized_from_inputs(inputs: &[Input]) -> TxInpoints {
        let n = inputs.len();
        if n == 0 {
            return TxInpoints::default();
        }

        let mut p = TxInpoints {
            // Worst case: every input has a unique parent.
            parent_tx_hashes: Vec::with_capacity(n),
            // Worst case: 1 count word + 1 vout word per input.
            vout_idxs: Vec::with_capacity(2 * n),
            subtree_index: 0,
        };

        for input in inputs {
            p.append_input(input.previous_tx_id, input.previous_tx_out_index);
        }

        p
    }
}

impl std::fmt::Display for TxInpoints {
    /// Matches the Go `String()` output format, which still names the
    /// packed field "Idxs" for log compatibility.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TxInpoints{{ParentTxHashes: [")?;

        for (i, h) in self.parent_tx_hashes.iter().enumerate() {
            if i > 0 {
                write!(f, " ")?;
            }
            write!(f, "{h}")?;
        }

        write!(f, "], Idxs: [")?;

        for i in 0..self.parent_tx_hashes.len() {
            if i > 0 {
                write!(f, " ")?;
            }

            write!(f, "[")?;
            for (j, v) in self.vout_slice_for_parent(i).iter().enumerate() {
                if j > 0 {
                    write!(f, " ")?;
                }
                write!(f, "{v}")?;
            }
            write!(f, "]")?;
        }

        write!(f, "]}}")
    }
}

/// The equivalent of go-subtree's `len32` clamp.
fn len32<T>(v: &[T]) -> u32 {
    if v.len() > u32::MAX as usize {
        return i32::MAX as u32;
    }

    v.len() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(parent: u8, vout: u32) -> Input {
        Input {
            previous_tx_id: Hash([parent; 32]),
            previous_tx_out_index: vout,
            ..Default::default()
        }
    }

    #[test]
    fn empty_tx_inpoints() {
        let p = TxInpoints::new();

        assert!(p.parent_tx_hashes.is_empty());
        assert_eq!(p.get_tx_inpoints(), vec![]);

        // round trip: count 0
        let b = p.serialize().unwrap();
        assert_eq!(b, vec![0, 0, 0, 0]);

        let p2 = TxInpoints::from_bytes(&b).unwrap();
        assert_eq!(p2, p);
    }

    #[test]
    fn dedup_and_packing() {
        // Three inputs: two from parent 1 (vouts 0, 2), one from parent 2.
        let inputs = vec![input(1, 0), input(2, 5), input(1, 2)];
        let p = TxInpoints::from_inputs(&inputs).unwrap();

        assert_eq!(p.parent_tx_hashes.len(), 2);
        assert_eq!(p.parent_tx_hashes[0], Hash([1; 32]));
        assert_eq!(p.parent_tx_hashes[1], Hash([2; 32]));

        assert_eq!(p.get_parent_vouts_at_index(0).unwrap(), &[0, 2]);
        assert_eq!(p.get_parent_vouts_at_index(1).unwrap(), &[5]);
        assert!(p.get_parent_vouts_at_index(2).is_err());

        let inpoints = p.get_tx_inpoints();
        assert_eq!(
            inpoints,
            vec![
                Inpoint { hash: Hash([1; 32]), index: 0 },
                Inpoint { hash: Hash([1; 32]), index: 2 },
                Inpoint { hash: Hash([2; 32]), index: 5 },
            ]
        );
    }

    #[test]
    fn serialize_round_trip() {
        let inputs = vec![input(1, 0), input(2, 5), input(1, 2), input(3, 9)];
        let p = TxInpoints::from_inputs(&inputs).unwrap();

        let b = p.serialize().unwrap();
        let p2 = TxInpoints::from_bytes(&b).unwrap();

        assert_eq!(p2.parent_tx_hashes, p.parent_tx_hashes);
        assert_eq!(p2.get_tx_inpoints(), p.get_tx_inpoints());

        // serialize is byte-stable
        assert_eq!(p2.serialize().unwrap(), b);
    }

    #[test]
    fn wire_format_layout() {
        let inputs = vec![input(7, 3)];
        let p = TxInpoints::from_inputs(&inputs).unwrap();
        let b = p.serialize().unwrap();

        // u32 count=1 | 32-byte hash | u32 vout-count=1 | u32 vout=3
        assert_eq!(b.len(), 4 + 32 + 4 + 4);
        assert_eq!(&b[..4], &[1, 0, 0, 0]);
        assert_eq!(&b[4..36], &[7u8; 32]);
        assert_eq!(&b[36..40], &[1, 0, 0, 0]);
        assert_eq!(&b[40..44], &[3, 0, 0, 0]);
    }

    #[test]
    fn from_packed() {
        let p = TxInpoints::from_packed(vec![Hash([1; 32])], vec![2, 7, 9]);

        assert_eq!(p.get_parent_vouts_at_index(0).unwrap(), &[7, 9]);
        assert_eq!(p.get_parent_tx_hash_at_index(0).unwrap(), Hash([1; 32]));
        assert!(p.get_parent_tx_hash_at_index(1).is_err());
    }

    #[test]
    fn serialize_invariant_violation_errors() {
        let p = TxInpoints::from_packed(vec![], vec![1, 0]);

        assert!(matches!(
            p.serialize().unwrap_err(),
            Error::ParentTxHashesMismatch
        ));
    }

    #[test]
    fn display_format() {
        let inputs = vec![input(1, 0), input(1, 2)];
        let p = TxInpoints::from_inputs(&inputs).unwrap();

        let s = p.to_string();

        assert!(s.starts_with("TxInpoints{ParentTxHashes: ["));
        assert!(s.contains("Idxs: [[0 2]]"));
    }

    #[test]
    fn from_tx_uses_inputs() {
        let mut tx = Tx::new();
        tx.inputs.push(input(9, 1));
        tx.inputs.push(input(9, 4));

        let p = TxInpoints::from_tx(&tx).unwrap();

        assert_eq!(p.parent_tx_hashes, vec![Hash([9; 32])]);
        assert_eq!(p.get_parent_vouts_at_index(0).unwrap(), &[1, 4]);
    }
}
