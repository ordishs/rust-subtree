//! Minimal Bitcoin transaction wire support, the internal replacement for the
//! small slice of go-bt that go-subtree depends on: stream parsing
//! (`Tx::read_from`, including extended-format detection), serialization,
//! txid computation, coinbase detection, and input inspection.
//!
//! Byte-level behavior matches go-bt v2.6.7 exactly.

use std::io::{Read, Write};

use crate::errors::{Error, Result};
use crate::hash::Hash;

/// The default sequence number for a transaction input, matching
/// go-bt's `DefaultSequenceNumber`.
pub const DEFAULT_SEQUENCE_NUMBER: u32 = 0xFFFF_FFFF;

/// A transaction input, the equivalent of `bt.Input`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    /// The txid of the previous transaction, in wire (little-endian) order.
    pub previous_tx_id: Hash,
    pub previous_tx_out_index: u32,
    pub unlocking_script: Vec<u8>,
    pub sequence_number: u32,
    /// Only populated when parsed from an extended-format stream.
    pub previous_tx_satoshis: u64,
    /// Only populated when parsed from an extended-format stream.
    pub previous_tx_script: Option<Vec<u8>>,
}

impl Default for Input {
    fn default() -> Self {
        Input {
            previous_tx_id: Hash::ZERO,
            previous_tx_out_index: 0,
            unlocking_script: Vec::new(),
            sequence_number: 0,
            previous_tx_satoshis: 0,
            previous_tx_script: None,
        }
    }
}

impl Input {
    /// The equivalent of go-bt's `Input.PreviousTxIDChainHash`.
    pub fn previous_tx_id_chain_hash(&self) -> &Hash {
        &self.previous_tx_id
    }

    fn read_from<R: Read>(r: &mut R, extended: bool) -> Result<Input> {
        let mut input = Input::default();

        let mut prev_txid = [0u8; 32];
        read_full(r, &mut prev_txid, "previousTxID(32)")?;
        input.previous_tx_id = Hash(prev_txid);

        let mut buf4 = [0u8; 4];
        read_full(r, &mut buf4, "previousTxID(4)")?;
        input.previous_tx_out_index = u32::from_le_bytes(buf4);

        let script_len = read_varint(r)?;
        let mut script = vec![0u8; script_len as usize];
        read_full(r, &mut script, "script")?;
        input.unlocking_script = script;

        read_full(r, &mut buf4, "sequence(4)")?;
        input.sequence_number = u32::from_le_bytes(buf4);

        if extended {
            let mut buf8 = [0u8; 8];
            read_full(r, &mut buf8, "prevSatoshis(8)")?;

            let prev_script_len = read_varint(r)?;
            let mut prev_script = vec![0u8; prev_script_len as usize];
            read_full(r, &mut prev_script, "previousTxScript")?;

            input.previous_tx_satoshis = u64::from_le_bytes(buf8);
            input.previous_tx_script = Some(prev_script);
        }

        Ok(input)
    }

    fn write_bytes(&self, h: &mut Vec<u8>) {
        h.extend_from_slice(&self.previous_tx_id.0);
        h.extend_from_slice(&self.previous_tx_out_index.to_le_bytes());
        write_varint(h, self.unlocking_script.len() as u64);
        h.extend_from_slice(&self.unlocking_script);
        h.extend_from_slice(&self.sequence_number.to_le_bytes());
    }

    fn write_extended_bytes(&self, h: &mut Vec<u8>) {
        self.write_bytes(h);
        h.extend_from_slice(&self.previous_tx_satoshis.to_le_bytes());

        match &self.previous_tx_script {
            Some(script) => {
                write_varint(h, script.len() as u64);
                h.extend_from_slice(script);
            }
            None => h.push(0x00),
        }
    }
}

/// A transaction output, the equivalent of `bt.Output`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Output {
    pub satoshis: u64,
    pub locking_script: Vec<u8>,
}

impl Output {
    fn read_from<R: Read>(r: &mut R) -> Result<Output> {
        let mut buf8 = [0u8; 8];
        read_full(r, &mut buf8, "satoshis(8)")?;

        let script_len = read_varint(r)?;
        let mut script = vec![0u8; script_len as usize];
        read_full(r, &mut script, "lockingScript")?;

        Ok(Output {
            satoshis: u64::from_le_bytes(buf8),
            locking_script: script,
        })
    }

    fn write_bytes(&self, h: &mut Vec<u8>) {
        h.extend_from_slice(&self.satoshis.to_le_bytes());
        write_varint(h, self.locking_script.len() as u64);
        h.extend_from_slice(&self.locking_script);
    }
}

/// A Bitcoin transaction, the equivalent of the slice of `bt.Tx` that
/// go-subtree uses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tx {
    pub version: u32,
    pub inputs: Vec<Input>,
    pub outputs: Vec<Output>,
    pub lock_time: u32,
    extended: bool,
}

impl Tx {
    /// Creates a new transaction with version 1, the equivalent of `bt.NewTx`.
    pub fn new() -> Tx {
        Tx {
            version: 1,
            ..Default::default()
        }
    }

    /// Parses a transaction from a byte slice, the equivalent of
    /// `bt.NewTxFromBytes` (the whole slice must be consumed).
    pub fn from_bytes(b: &[u8]) -> Result<Tx> {
        let mut cursor = b;
        let tx = Tx::read_from(&mut cursor)?;

        if !cursor.is_empty() {
            return Err(Error::io(
                "nLockTime length must be 4 bytes long",
                std::io::Error::new(std::io::ErrorKind::InvalidData, "trailing bytes"),
            ));
        }

        Ok(tx)
    }

    /// Reads a transaction from the reader, the equivalent of `bt.Tx.ReadFrom`.
    ///
    /// Detects extended-format ("EF") transactions exactly as go-bt does: a
    /// zero input count followed by a zero output count followed by the
    /// big-endian marker 0x000000EF switches the parser to extended mode.
    ///
    /// Returns `Error::Eof` when the stream is cleanly exhausted at a field
    /// boundary (zero bytes read for the next field), matching the io.EOF
    /// semantics that go-subtree's streaming readers rely on.
    pub fn read_from<R: Read>(r: &mut R) -> Result<Tx> {
        let mut tx = Tx::default();

        let mut buf4 = [0u8; 4];
        read_full(r, &mut buf4, "version(4)")?;
        tx.version = u32::from_le_bytes(buf4);

        let mut input_count = read_varint(r)?;
        let mut output_count: u64 = 0;
        let mut have_output_count = false;

        // If the input count is 0, we may be parsing an incomplete
        // transaction, or an extended-format transaction.
        if input_count == 0 {
            output_count = read_varint(r)?;
            have_output_count = true;

            if output_count == 0 {
                // Read in lock time
                read_full(r, &mut buf4, "locktime(4)")?;

                if u32::from_be_bytes(buf4) != 0xEF {
                    tx.lock_time = u32::from_le_bytes(buf4);
                    return Ok(tx);
                }

                tx.extended = true;
                input_count = read_varint(r)?;
            }
        }

        for _ in 0..input_count {
            tx.inputs.push(Input::read_from(r, tx.extended)?);
        }

        if input_count > 0 || tx.extended {
            // Re-read the actual output count
            output_count = read_varint(r)?;
            have_output_count = true;
        }

        debug_assert!(have_output_count);

        for _ in 0..output_count {
            tx.outputs.push(Output::read_from(r)?);
        }

        read_full(r, &mut buf4, "locktime(4)")?;
        tx.lock_time = u32::from_le_bytes(buf4);

        Ok(tx)
    }

    /// Returns true if the transaction was parsed from (or marked as)
    /// extended format, or if every input carries its previous locking
    /// script. The equivalent of `bt.Tx.IsExtended`.
    pub fn is_extended(&self) -> bool {
        if self.extended {
            return true;
        }

        !self.inputs.is_empty()
            && self
                .inputs
                .iter()
                .all(|i| i.previous_tx_script.is_some())
    }

    /// Sets the extended flag, the equivalent of `bt.Tx.SetExtended`.
    pub fn set_extended(&mut self, extended: bool) {
        self.extended = extended;
    }

    /// Determines if this transaction is a coinbase, the equivalent of
    /// `bt.Tx.IsCoinbase`.
    pub fn is_coinbase(&self) -> bool {
        if self.inputs.len() != 1 {
            return false;
        }

        if self.inputs[0].previous_tx_id != Hash::ZERO {
            return false;
        }

        self.inputs[0].previous_tx_out_index == DEFAULT_SEQUENCE_NUMBER
            || self.inputs[0].sequence_number == DEFAULT_SEQUENCE_NUMBER
    }

    /// Encodes the transaction in standard format, the equivalent of
    /// `bt.Tx.Bytes`.
    pub fn bytes(&self) -> Vec<u8> {
        self.to_bytes_helper(false)
    }

    /// Encodes the transaction in extended format, the equivalent of
    /// `bt.Tx.ExtendedBytes`.
    pub fn extended_bytes(&self) -> Vec<u8> {
        self.to_bytes_helper(true)
    }

    /// Returns the serialized byte representation: extended format if the
    /// transaction is extended, standard otherwise. The equivalent of
    /// `bt.Tx.SerializeBytes`.
    pub fn serialize_bytes(&self) -> Vec<u8> {
        if self.is_extended() {
            self.extended_bytes()
        } else {
            self.bytes()
        }
    }

    /// Writes the serialized transaction to the writer, the equivalent of
    /// `bt.Tx.SerializeTo`.
    pub fn serialize_to<W: Write>(&self, w: &mut W) -> Result<u64> {
        let b = self.serialize_bytes();

        w.write_all(&b).map_err(Error::TransactionWrite)?;

        Ok(b.len() as u64)
    }

    /// Computes the transaction ID (double SHA256 of the standard-format
    /// serialization), the equivalent of `bt.Tx.TxIDChainHash`.
    pub fn txid_chain_hash(&self) -> Hash {
        Hash::double_sha256(&self.bytes())
    }

    /// The transaction ID as a display-order hex string, the equivalent of
    /// `bt.Tx.TxID`.
    pub fn txid(&self) -> String {
        self.txid_chain_hash().to_string()
    }

    fn to_bytes_helper(&self, extended: bool) -> Vec<u8> {
        let mut h = Vec::with_capacity(1024);

        h.extend_from_slice(&self.version.to_le_bytes());

        if extended {
            h.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x00, 0xEF]);
        }

        write_varint(&mut h, self.inputs.len() as u64);

        for input in &self.inputs {
            if extended {
                input.write_extended_bytes(&mut h);
            } else {
                input.write_bytes(&mut h);
            }
        }

        write_varint(&mut h, self.outputs.len() as u64);

        for output in &self.outputs {
            output.write_bytes(&mut h);
        }

        h.extend_from_slice(&self.lock_time.to_le_bytes());

        h
    }
}

/// Reads exactly buf.len() bytes. Returns `Error::Eof` if zero bytes were
/// available (clean end-of-stream) and `Error::UnexpectedEof` on a partial
/// read, matching Go's `io.ReadFull` semantics.
pub(crate) fn read_full<R: Read>(
    r: &mut R,
    buf: &mut [u8],
    context: &'static str,
) -> Result<()> {
    let mut read = 0usize;

    while read < buf.len() {
        match r.read(&mut buf[read..]) {
            Ok(0) => {
                if read == 0 {
                    return Err(Error::Eof);
                }

                return Err(Error::UnexpectedEof(context));
            }
            Ok(n) => read += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::io(context, e)),
        }
    }

    Ok(())
}

/// Reads a Bitcoin varint, matching `bt.VarInt.ReadFrom` (including its EOF
/// semantics: missing first byte yields `Error::Eof`).
pub(crate) fn read_varint<R: Read>(r: &mut R) -> Result<u64> {
    let mut b = [0u8; 1];
    read_full(r, &mut b, "varint discriminator")?;

    match b[0] {
        0xff => {
            let mut buf = [0u8; 8];
            read_full(r, &mut buf, "varint(8)")?;
            Ok(u64::from_le_bytes(buf))
        }
        0xfe => {
            let mut buf = [0u8; 4];
            read_full(r, &mut buf, "varint(4)")?;
            Ok(u64::from(u32::from_le_bytes(buf)))
        }
        0xfd => {
            let mut buf = [0u8; 2];
            read_full(r, &mut buf, "varint(2)")?;
            Ok(u64::from(u16::from_le_bytes(buf)))
        }
        n => Ok(u64::from(n)),
    }
}

/// Appends a Bitcoin varint, matching `bt.VarInt.Bytes`.
pub(crate) fn write_varint(h: &mut Vec<u8>, n: u64) {
    if n < 0xfd {
        h.push(n as u8);
    } else if n <= 0xffff {
        h.push(0xfd);
        h.extend_from_slice(&(n as u16).to_le_bytes());
    } else if n <= 0xffff_ffff {
        h.push(0xfe);
        h.extend_from_slice(&(n as u32).to_le_bytes());
    } else {
        h.push(0xff);
        h.extend_from_slice(&n.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A real mainnet transaction (1 input, 2 P2PKH outputs), standard format,
    // taken from go-bt's tx_test.go (TestVersion).
    const TX_HEX: &str = "01000000014c6ec863cf3e0284b407a1a1b8138c76f98280812cb9653231f385a0305fc76f010000006b483045022100f01c1a1679c9437398d691c8497f278fa2d615efc05115688bf2c3335b45c88602201b54437e54fb53bc50545de44ea8c64e9e583952771fcc663c8687dc2638f7854121037e87bbd3b680748a74372640628a8f32d3a841ceeef6f75626ab030c1a04824fffffffff021d784500000000001976a914e9b62e25d4c6f97287dfe62f8063b79a9638c84688ac60d64f00000000001976a914bb4bca2306df66d72c6e44a470873484d8808b8888ac00000000";

    // A real mainnet coinbase transaction, from go-bt's tx_test.go (TestTxIsCoinbase).
    const COINBASE_TX_HEX: &str = "01000000010000000000000000000000000000000000000000000000000000000000000000ffffffff4303bfea07322f53696d6f6e204f726469736820616e642053747561727420467265656d616e206d61646520746869732068617070656e2f9a46434790f7dbdea3430000ffffffff018a08ac4a000000001976a9148bf10d323ac757268eb715e613cb8e8e1d1793aa88ac00000000";

    fn tx_bytes() -> Vec<u8> {
        hex::decode(TX_HEX).unwrap()
    }

    #[test]
    fn parse_and_reserialize_standard_tx() {
        let b = tx_bytes();
        let tx = Tx::from_bytes(&b).unwrap();

        assert_eq!(tx.version, 1);
        assert_eq!(tx.inputs.len(), 1);
        assert_eq!(tx.outputs.len(), 2);
        assert_eq!(tx.lock_time, 0);
        assert!(!tx.is_extended());
        assert!(!tx.is_coinbase());

        assert_eq!(tx.bytes(), b);
        assert_eq!(tx.serialize_bytes(), b);
    }

    #[test]
    fn read_from_stream_two_txs_then_eof() {
        let mut stream = tx_bytes();
        stream.extend_from_slice(&tx_bytes());

        let mut cursor: &[u8] = &stream;

        let tx1 = Tx::read_from(&mut cursor).unwrap();
        let tx2 = Tx::read_from(&mut cursor).unwrap();

        assert_eq!(tx1, tx2);

        let err = Tx::read_from(&mut cursor).unwrap_err();
        assert!(err.is_eof());
    }

    #[test]
    fn truncated_tx_is_unexpected_eof_not_eof() {
        let b = tx_bytes();
        let mut cursor = &b[..40];

        let err = Tx::read_from(&mut cursor).unwrap_err();
        assert!(!err.is_eof());
    }

    #[test]
    fn real_coinbase_tx_round_trip() {
        let b = hex::decode(COINBASE_TX_HEX).unwrap();
        let tx = Tx::from_bytes(&b).unwrap();

        assert!(tx.is_coinbase());
        assert_eq!(tx.inputs.len(), 1);
        assert_eq!(tx.bytes(), b);
    }

    #[test]
    fn coinbase_detection() {
        let mut tx = Tx::new();
        tx.inputs.push(Input {
            previous_tx_id: Hash::ZERO,
            previous_tx_out_index: 0xFFFF_FFFF,
            unlocking_script: vec![0x03, 0x01, 0x02, 0x03],
            sequence_number: 0xFFFF_FFFF,
            ..Default::default()
        });

        assert!(tx.is_coinbase());

        tx.inputs[0].previous_tx_id = Hash([1u8; 32]);
        assert!(!tx.is_coinbase());
    }

    #[test]
    fn extended_format_round_trip() {
        let b = tx_bytes();
        let mut tx = Tx::from_bytes(&b).unwrap();

        tx.inputs[0].previous_tx_satoshis = 5000;
        tx.inputs[0].previous_tx_script = Some(vec![0x51]); // OP_TRUE

        let eb = tx.extended_bytes();

        // The extended marker sits after the 4-byte version.
        assert_eq!(&eb[4..10], &[0x00, 0x00, 0x00, 0x00, 0x00, 0xEF]);

        let parsed = Tx::from_bytes(&eb).unwrap();

        assert!(parsed.is_extended());
        assert_eq!(parsed.inputs[0].previous_tx_satoshis, 5000);
        assert_eq!(parsed.inputs[0].previous_tx_script, Some(vec![0x51]));
        assert_eq!(parsed.lock_time, tx.lock_time);
        assert_eq!(parsed.outputs, tx.outputs);

        // Standard-format bytes (and therefore the txid) are unchanged.
        assert_eq!(parsed.bytes(), b);
        assert_eq!(parsed.txid_chain_hash(), tx.txid_chain_hash());

        // serialize_bytes preserves extended format.
        assert_eq!(parsed.serialize_bytes(), eb);
    }

    #[test]
    fn varint_round_trip() {
        for n in [0u64, 1, 0xfc, 0xfd, 0xffff, 0x10000, 0xffff_ffff, 0x1_0000_0000] {
            let mut buf = Vec::new();
            write_varint(&mut buf, n);

            let mut cursor: &[u8] = &buf;
            assert_eq!(read_varint(&mut cursor).unwrap(), n);
            assert!(cursor.is_empty());
        }
    }

    #[test]
    fn zero_input_tx_with_outputs() {
        // version=1, 0 inputs, 1 output (0 satoshis, empty script), locktime=0
        let mut raw = Vec::new();
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.push(0); // input count
        raw.push(1); // output count
        raw.extend_from_slice(&0u64.to_le_bytes());
        raw.push(0); // script len
        raw.extend_from_slice(&0u32.to_le_bytes());

        let tx = Tx::from_bytes(&raw).unwrap();

        assert_eq!(tx.inputs.len(), 0);
        assert_eq!(tx.outputs.len(), 1);
        assert!(!tx.is_extended());
        assert_eq!(tx.bytes(), raw);
    }

    #[test]
    fn zero_input_zero_output_tx() {
        // version=0xFFFFFFFF, 0 inputs, 0 outputs, locktime=0xFFFFFFFF —
        // the coinbase placeholder tx shape.
        let mut raw = Vec::new();
        raw.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        raw.push(0);
        raw.push(0);
        raw.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

        let tx = Tx::from_bytes(&raw).unwrap();

        assert_eq!(tx.version, 0xFFFF_FFFF);
        assert_eq!(tx.lock_time, 0xFFFF_FFFF);
        assert!(tx.inputs.is_empty());
        assert!(tx.outputs.is_empty());
        assert_eq!(tx.bytes(), raw);
    }
}
