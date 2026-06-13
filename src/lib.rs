//! A Rust library for efficiently managing Bitcoin SV merkle tree subtree
//! structures: a behavior-identical replacement for
//! [go-subtree](https://github.com/bsv-blockchain/go-subtree).
//!
//! Wire formats (subtree, subtree meta, tx inpoints, subtree data) are
//! byte-identical to the Go implementation, and merkle roots / proofs are
//! computed with the same double-SHA256 rules, so the two libraries
//! interoperate on the same stored data.
//!
//! # Feature flags
//! - `mmap` (default): file-backed mmap node storage
//!   (`Subtree::new_tree_mmap`, `Subtree::from_reader_mmap`)
//! - `parallel` (default): rayon-parallel merkle computation for large
//!   levels, the equivalent of go-subtree's goroutine fan-out
//! - `serde`: JSON serialization of [`Node`] with the same field names as
//!   the Go struct tags (`txid`, `fee`, `size`)

mod coinbase_placeholder;
mod errors;
mod hash;
mod inpoints;
mod merkle;
mod power_of_two;
mod storage;
mod subtree;
mod subtree_data;
mod subtree_meta;
mod tx;
mod txmap;

pub use coinbase_placeholder::{
    is_coinbase_placeholder_tx, COINBASE_PLACEHOLDER_HASH, FROZEN_BYTES, FROZEN_BYTES_TX_HASH,
};
pub use errors::{Error, Result};
pub use hash::{Hash, HASH_SIZE};
pub use inpoints::{Inpoint, TxInpoints};
pub use merkle::{build_merkle_tree_store_from_bytes, get_merkle_proof_for_coinbase};
pub use power_of_two::{
    ceil_power_of_two, is_power_of_two, next_lower_power_of_two, next_power_of_two,
};
pub use subtree::{
    deserialize_nodes_from_reader, deserialize_subtree_conflicting_from_reader, Node, Subtree,
};
pub use subtree_data::{read_transaction_chunk, write_transaction_chunk, SubtreeData};
pub use subtree_meta::SubtreeMeta;
pub use tx::{Input, Output, Tx, DEFAULT_SEQUENCE_NUMBER};
pub use txmap::{TxHashMap, TxMap};
