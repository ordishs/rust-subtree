//! Coinbase placeholder handling, the port of go-subtree's
//! coinbase_placeholder.go.

use crate::hash::Hash;
use crate::tx::Tx;

/// The coinbase placeholder hash: 32 bytes of 0xFF. The equivalent of both
/// `CoinbasePlaceholder` and `CoinbasePlaceholderHashValue` in go-subtree
/// (Rust needs no separate array/hash/pointer forms).
pub const COINBASE_PLACEHOLDER_HASH: Hash = Hash([0xFF; 32]);

/// The frozen transaction bytes used for placeholder transactions:
/// 36 bytes of 0xFF (a 32-byte txid plus a 4-byte vout).
pub const FROZEN_BYTES: [u8; 36] = [0xFF; 36];

/// The hash portion (first 32 bytes) of [`FROZEN_BYTES`], the equivalent of
/// `FrozenBytesTxHash`.
pub const FROZEN_BYTES_TX_HASH: Hash = Hash([0xFF; 32]);

/// Generates the coinbase placeholder transaction: version and locktime both
/// 0xFFFFFFFF with no inputs or outputs.
fn generate_coinbase_placeholder_tx() -> Tx {
    let mut tx = Tx::new();
    tx.version = 0xFFFF_FFFF;
    tx.lock_time = 0xFFFF_FFFF;

    tx
}

/// Checks if the given transaction is a coinbase placeholder transaction,
/// the equivalent of `IsCoinbasePlaceHolderTx`.
pub fn is_coinbase_placeholder_tx(tx: &Tx) -> bool {
    let placeholder = generate_coinbase_placeholder_tx();

    tx.txid_chain_hash() == placeholder.txid_chain_hash()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from coinbase_placeholder_test.go
    #[test]
    fn placeholder_tx_is_detected() {
        let tx = generate_coinbase_placeholder_tx();

        assert!(is_coinbase_placeholder_tx(&tx));
    }

    #[test]
    fn normal_tx_is_not_placeholder() {
        let tx = Tx::new();

        assert!(!is_coinbase_placeholder_tx(&tx));
    }

    #[test]
    fn placeholder_constants() {
        assert_eq!(COINBASE_PLACEHOLDER_HASH.0, [0xFF; 32]);
        assert_eq!(&FROZEN_BYTES[..32], COINBASE_PLACEHOLDER_HASH.as_ref());
    }
}
