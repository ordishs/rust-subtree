//! Subtree transaction data, the port of go-subtree's subtree_data.go.
//! Links full transaction data to subtree nodes; index i in `txs` matches
//! node i in the subtree.

use std::io::{Read, Write};

use crate::coinbase_placeholder::COINBASE_PLACEHOLDER_HASH;
use crate::errors::{Error, Result};
use crate::hash::Hash;
use crate::subtree::Subtree;
use crate::tx::Tx;

/// The data associated with a subtree, the equivalent of `subtree.Data`.
#[derive(Debug, Clone)]
pub struct SubtreeData<'a> {
    pub subtree: &'a Subtree,
    pub txs: Vec<Option<Tx>>,
}

impl<'a> SubtreeData<'a> {
    /// Creates a new SubtreeData sized to the subtree's capacity, the
    /// equivalent of `NewSubtreeData`.
    pub fn new(subtree: &'a Subtree) -> SubtreeData<'a> {
        SubtreeData {
            subtree,
            txs: vec![None; subtree.size()],
        }
    }

    /// Creates a new SubtreeData from serialized transaction bytes, the
    /// equivalent of `NewSubtreeDataFromBytes`.
    pub fn from_bytes(subtree: &'a Subtree, data_bytes: &[u8]) -> Result<SubtreeData<'a>> {
        SubtreeData::from_reader(subtree, data_bytes)
    }

    /// Creates a new SubtreeData by streaming transactions from a reader,
    /// the equivalent of `NewSubtreeDataFromReader`.
    pub fn from_reader<R: Read>(subtree: &'a Subtree, mut reader: R) -> Result<SubtreeData<'a>> {
        let nodes = subtree.nodes();

        if nodes.is_empty() {
            return Err(Error::SubtreeNodesEmpty);
        }

        let mut tx_index = if nodes[0].hash == COINBASE_PLACEHOLDER_HASH {
            1
        } else {
            0
        };

        let mut s = SubtreeData {
            subtree,
            txs: vec![None; subtree.length()],
        };

        loop {
            let tx = match Tx::read_from(&mut reader) {
                Ok(tx) => tx,
                Err(e) if e.is_eof() => break,
                Err(e) => {
                    return Err(Error::TransactionRead {
                        index: tx_index,
                        source: Box::new(e),
                    })
                }
            };

            if tx_index == 1 && tx.is_coinbase() {
                // we got the coinbase tx as the first tx; store it at slot 0
                // and continue without advancing
                s.txs[0] = Some(tx);
                continue;
            }

            if tx_index >= nodes.len() {
                return Err(Error::TxIndexOutOfBounds);
            }

            if nodes[tx_index].hash != tx.txid_chain_hash() {
                return Err(Error::TxHashMismatch);
            }

            s.txs[tx_index] = Some(tx);
            tx_index += 1;
        }

        Ok(s)
    }

    /// Returns the root hash of the underlying subtree, the equivalent of
    /// `Data.RootHash`.
    pub fn root_hash(&self) -> Option<Hash> {
        self.subtree.root_hash()
    }

    /// Adds a transaction at the specified index, the equivalent of
    /// `AddTx`. The transaction's id must match the subtree node at that
    /// index (except for the coinbase at slot 0 of a placeholder-led
    /// subtree).
    pub fn add_tx(&mut self, tx: Tx, index: usize) -> Result<()> {
        let nodes = self.subtree.nodes();

        if index == 0
            && tx.is_coinbase()
            && nodes[index].hash == COINBASE_PLACEHOLDER_HASH
        {
            self.txs[index] = Some(tx);

            return Ok(());
        }

        if nodes[index].hash != tx.txid_chain_hash() {
            return Err(Error::TxHashMismatch);
        }

        self.txs[index] = Some(tx);

        Ok(())
    }

    /// Serializes all transactions (skipping the coinbase placeholder slot),
    /// the equivalent of `Data.Serialize`.
    pub fn serialize(&self) -> Result<Vec<u8>> {
        let nodes = self.subtree.nodes();

        if nodes.is_empty() {
            return Err(Error::SubtreeNodesEmpty);
        }

        let tx_start_index = if nodes[0].hash == COINBASE_PLACEHOLDER_HASH {
            1
        } else {
            0
        };

        // check the data in the subtree matches the data in the tx data
        let subtree_len = self.subtree.length();
        for i in tx_start_index..subtree_len {
            if self.txs[i].is_none() && i != 0 {
                return Err(Error::SubtreeLengthMismatch);
            }
        }

        let mut buf = Vec::with_capacity(32 * 1024);

        for i in tx_start_index..subtree_len {
            // Go nil-dereferences here when slot 0 is legitimately empty;
            // we surface it as an error instead.
            let tx = self.txs[i].as_ref().ok_or(Error::TransactionNil)?;

            buf.extend_from_slice(&tx.serialize_bytes());
        }

        Ok(buf)
    }

    /// Writes a range of transactions directly to a writer, the equivalent
    /// of `WriteTransactionsToWriter`. The range is [start_idx, end_idx);
    /// the coinbase placeholder slot is skipped; a missing transaction is an
    /// error.
    pub fn write_transactions_to_writer<W: Write>(
        &self,
        w: &mut W,
        start_idx: usize,
        end_idx: usize,
    ) -> Result<()> {
        let nodes = self.subtree.nodes();

        for i in start_idx..end_idx {
            // Skip coinbase placeholder if it's the first transaction
            if i == 0 && !nodes.is_empty() && nodes[0].hash == COINBASE_PLACEHOLDER_HASH {
                continue;
            }

            let tx = self.txs[i].as_ref().ok_or(Error::TransactionNil)?;

            tx.serialize_to(w)?;
        }

        Ok(())
    }

    /// Reads a range of transactions from a reader into this SubtreeData,
    /// the equivalent of `ReadTransactionsFromReader`. Returns the number of
    /// transactions read; stops early at end of stream.
    pub fn read_transactions_from_reader<R: Read>(
        &mut self,
        mut r: R,
        start_idx: usize,
        end_idx: usize,
    ) -> Result<usize> {
        let nodes = self.subtree.nodes();

        if nodes.is_empty() {
            return Err(Error::SubtreeNodesEmpty);
        }

        let mut txs_read = 0usize;

        for i in start_idx..end_idx {
            // Skip coinbase placeholder
            if i == 0 && nodes[0].hash == COINBASE_PLACEHOLDER_HASH {
                continue;
            }

            let tx = match Tx::read_from(&mut r) {
                Ok(tx) => tx,
                Err(e) if e.is_eof() => break,
                Err(e) => {
                    return Err(Error::TransactionRead {
                        index: i,
                        source: Box::new(e),
                    })
                }
            };

            // Validate tx hash matches expected
            if nodes[i].hash != tx.txid_chain_hash() {
                return Err(Error::TxHashMismatch);
            }

            self.txs[i] = Some(tx);
            txs_read += 1;
        }

        Ok(txs_read)
    }
}

/// Writes a slice of transactions directly to a writer, skipping missing
/// entries. The equivalent of the free function `WriteTransactionChunk`.
pub fn write_transaction_chunk<W: Write>(w: &mut W, txs: &[Option<Tx>]) -> Result<()> {
    for tx in txs.iter().flatten() {
        let tx_bytes = tx.serialize_bytes();

        w.write_all(&tx_bytes).map_err(Error::TransactionWrite)?;
    }

    Ok(())
}

/// Reads and validates a chunk of transactions from a reader against the
/// subtree structure, the equivalent of the free function
/// `ReadTransactionChunk`.
pub fn read_transaction_chunk<R: Read>(
    mut r: R,
    subtree: &Subtree,
    start_idx: usize,
    count: usize,
) -> Result<Vec<Tx>> {
    let nodes = subtree.nodes();

    if nodes.is_empty() {
        return Err(Error::SubtreeNodesEmpty);
    }

    let mut txs = Vec::with_capacity(count);

    for i in 0..count {
        let idx = start_idx + i;
        if idx >= nodes.len() {
            break; // Reached end of subtree
        }

        // Skip coinbase placeholder
        if idx == 0 && nodes[0].hash == COINBASE_PLACEHOLDER_HASH {
            continue;
        }

        let tx = match Tx::read_from(&mut r) {
            Ok(tx) => tx,
            Err(e) if e.is_eof() => break,
            Err(e) => {
                return Err(Error::TransactionRead {
                    index: idx,
                    source: Box::new(e),
                })
            }
        };

        // Validate tx hash matches expected
        if nodes[idx].hash != tx.txid_chain_hash() {
            return Err(Error::TxHashMismatch);
        }

        txs.push(tx);
    }

    Ok(txs)
}
