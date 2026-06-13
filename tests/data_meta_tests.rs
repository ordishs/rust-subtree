//! Port of go-subtree's subtree_data_test.go and subtree_meta_test.go.

use subtree::{
    is_coinbase_placeholder_tx, read_transaction_chunk, write_transaction_chunk, Error, Hash,
    Subtree, SubtreeData, SubtreeMeta, Tx, TxInpoints,
};

// The same base transaction subtree_data_test.go uses (extended format).
const BASE_TX_HEX: &str = "010000000000000000ef0158ef6d539bf88c850103fa127a92775af48dba580c36bbde4dc6d8b9da83256d050000006a47304402200ca69c5672d0e0471cd4ff1f9993f16103fc29b98f71e1a9760c828b22cae61c0220705e14aa6f3149130c3a6aa8387c51e4c80c6ae52297b2dabfd68423d717be4541210286dbe9cd647f83a4a6b29d2a2d3227a897a4904dc31769502cb013cbe5044dddffffffff8c2f6002000000001976a914308254c746057d189221c36418ba93337de33bc988ac03002d3101000000001976a91498cde576de501ceb5bb1962c6e49a4d1af17730788ac80969800000000001976a914eb7772212c334c0bdccee75c0369aa675fc21d2088ac706b9600000000001976a914a32f7eaae3afd5f73a2d6009b93f91aa11d16eef88ac00000000";

// The same coinbase tx the Go test uses.
const COINBASE_TX_HEX: &str = "02000000010000000000000000000000000000000000000000000000000000000000000000ffffffff03510101ffffffff0100f2052a01000000232103656065e6886ca1e947de3471c9e723673ab6ba34724476417fa9fcef8bafa604ac00000000";

fn tx_v(version: u32) -> Tx {
    let mut tx = Tx::from_bytes(&hex::decode(BASE_TX_HEX).unwrap()).unwrap();
    tx.version = version;

    tx
}

fn coinbase_tx() -> Tx {
    Tx::from_bytes(&hex::decode(COINBASE_TX_HEX).unwrap()).unwrap()
}

fn setup_subtree() -> (Subtree, [Tx; 4]) {
    let txs = [tx_v(1), tx_v(2), tx_v(3), tx_v(4)];

    let mut subtree = Subtree::new_tree(2).unwrap();
    for (i, tx) in txs.iter().enumerate() {
        subtree
            .add_node(tx.txid_chain_hash(), 111, (i + 1) as u64)
            .unwrap();
    }

    (subtree, txs)
}

#[test]
fn base_tx_parses_as_extended() {
    let tx = tx_v(1);

    assert!(tx.is_extended());
    assert_eq!(tx.inputs.len(), 1);
    assert_eq!(tx.outputs.len(), 3);
    assert!(!tx.is_coinbase());
    assert!(coinbase_tx().is_coinbase());
}

// ------------------------------------------------------------------
// SubtreeData (subtree_data_test.go)
// ------------------------------------------------------------------

// TestNewSubtreeData "create new subtree data"
#[test]
fn new_subtree_data() {
    let (subtree, _) = setup_subtree();

    let subtree_data = SubtreeData::new(&subtree);

    assert_eq!(subtree_data.txs.len(), subtree.size());
    assert_eq!(subtree_data.txs.len(), 4);
    assert!(subtree_data.txs.iter().all(|t| t.is_none()));
}

// TestNewSubtreeData "add transaction successfully" / "mismatched hash"
#[test]
fn add_tx() {
    let tx1 = tx_v(1);
    let tx2 = tx_v(2);

    let mut subtree = Subtree::new_tree(2).unwrap();
    subtree.add_node(tx1.txid_chain_hash(), 111, 0).unwrap();

    let mut subtree_data = SubtreeData::new(&subtree);

    subtree_data.add_tx(tx1.clone(), 0).unwrap();
    assert_eq!(subtree_data.txs[0], Some(tx1));

    // mismatched hash
    let mut subtree2 = Subtree::new_tree(2).unwrap();
    subtree2.add_node(tx_v(1).txid_chain_hash(), 111, 0).unwrap();

    let mut subtree_data2 = SubtreeData::new(&subtree2);
    let err = subtree_data2.add_tx(tx2, 0).unwrap_err();

    assert!(matches!(err, Error::TxHashMismatch));
    assert!(subtree_data2.txs[0].is_none());
}

// TestNewSubtreeData "add with coinbase tx"
#[test]
fn add_tx_with_coinbase() {
    let tx1 = tx_v(1);
    let cb = coinbase_tx();

    let mut subtree = Subtree::new_tree(2).unwrap();
    subtree.add_coinbase_node().unwrap();
    subtree.add_node(tx1.txid_chain_hash(), 111, 0).unwrap();

    let mut subtree_data = SubtreeData::new(&subtree);

    subtree_data.add_tx(cb.clone(), 0).unwrap();
    subtree_data.add_tx(tx1.clone(), 1).unwrap();

    assert_eq!(subtree_data.txs[0], Some(cb));
    assert_eq!(subtree_data.txs[1], Some(tx1));
}

fn setup_data<'a>(subtree: &'a Subtree, txs: &[Tx; 4]) -> SubtreeData<'a> {
    let mut subtree_data = SubtreeData::new(subtree);

    for (i, tx) in txs.iter().enumerate() {
        subtree_data.add_tx(tx.clone(), i).unwrap();
    }

    subtree_data
}

// TestSerialize "serialize subtree data" + TestNewSubtreeDataFromBytes
#[test]
fn serialize_and_from_bytes_round_trip() {
    let (subtree, txs) = setup_subtree();
    let subtree_data = setup_data(&subtree, &txs);

    let serialized = subtree_data.serialize().unwrap();

    // the serialization is the concatenation of the txs' serialize_bytes
    let expected: Vec<u8> = txs.iter().flat_map(|t| t.serialize_bytes()).collect();
    assert_eq!(serialized, expected);

    let from_bytes = SubtreeData::from_bytes(&subtree, &serialized).unwrap();

    for (got, want) in from_bytes.txs.iter().zip(&txs) {
        assert_eq!(got.as_ref(), Some(want));
    }

    // byte-stable
    assert_eq!(from_bytes.serialize().unwrap(), serialized);
}

// TestSerialize "serialize with missing transactions"
#[test]
fn serialize_with_missing_transactions() {
    let (subtree, txs) = setup_subtree();

    let mut subtree_data = SubtreeData::new(&subtree);
    subtree_data.add_tx(txs[0].clone(), 0).unwrap();
    // txs 1..3 missing

    let err = subtree_data.serialize().unwrap_err();
    assert!(matches!(err, Error::SubtreeLengthMismatch));
}

// TestNewSubtreeDataFromBytes "create from invalid bytes"
#[test]
fn from_invalid_bytes() {
    let (subtree, _) = setup_subtree();

    let result = SubtreeData::from_bytes(&subtree, &[1, 2, 3]);
    assert!(result.is_err());
}

// serializeFromReader with coinbase placeholder subtree: coinbase arrives
// first in the stream and lands in slot 0
#[test]
fn from_reader_with_coinbase_placeholder() {
    let cb = coinbase_tx();
    let tx1 = tx_v(1);
    let tx2 = tx_v(2);

    let mut subtree = Subtree::new_tree(2).unwrap();
    subtree.add_coinbase_node().unwrap();
    subtree.add_node(tx1.txid_chain_hash(), 111, 0).unwrap();
    subtree.add_node(tx2.txid_chain_hash(), 111, 0).unwrap();

    let mut stream = Vec::new();
    stream.extend_from_slice(&cb.serialize_bytes());
    stream.extend_from_slice(&tx1.serialize_bytes());
    stream.extend_from_slice(&tx2.serialize_bytes());

    let data = SubtreeData::from_reader(&subtree, &stream[..]).unwrap();

    assert_eq!(data.txs[0], Some(cb));
    assert_eq!(data.txs[1], Some(tx1));
    assert_eq!(data.txs[2], Some(tx2));
}

// TestSerializeFromReaderErrors "empty subtree nodes"
#[test]
fn from_reader_empty_subtree_errors() {
    let subtree = Subtree::new_tree(2).unwrap();

    let err = SubtreeData::from_reader(&subtree, &[][..]).unwrap_err();
    assert!(matches!(err, Error::SubtreeNodesEmpty));
}

// TestSerializeFromReaderErrors "tx index out of bounds"
#[test]
fn from_reader_tx_index_out_of_bounds() {
    let tx1 = tx_v(1);

    let mut subtree = Subtree::new_tree(0).unwrap(); // 1 slot
    subtree.add_node(tx1.txid_chain_hash(), 111, 0).unwrap();

    // two txs in the stream for a 1-node subtree
    let mut stream = Vec::new();
    stream.extend_from_slice(&tx1.serialize_bytes());
    stream.extend_from_slice(&tx1.serialize_bytes());

    let err = SubtreeData::from_reader(&subtree, &stream[..]).unwrap_err();
    assert!(matches!(err, Error::TxIndexOutOfBounds));
}

// hash mismatch while streaming
#[test]
fn from_reader_hash_mismatch() {
    let (subtree, txs) = setup_subtree();

    // stream the txs out of order
    let mut stream = Vec::new();
    stream.extend_from_slice(&txs[1].serialize_bytes());
    stream.extend_from_slice(&txs[0].serialize_bytes());

    let err = SubtreeData::from_reader(&subtree, &stream[..]).unwrap_err();
    assert!(matches!(err, Error::TxHashMismatch));
}

// TestDataRootHash
#[test]
fn data_root_hash() {
    let (subtree, txs) = setup_subtree();
    let subtree_data = setup_data(&subtree, &txs);

    assert_eq!(subtree_data.root_hash(), subtree.root_hash());
}

// TestWriteTransactionsToWriter
#[test]
fn write_transactions_to_writer() {
    let (subtree, txs) = setup_subtree();
    let subtree_data = setup_data(&subtree, &txs);

    // full range
    let mut buf = Vec::new();
    subtree_data
        .write_transactions_to_writer(&mut buf, 0, 4)
        .unwrap();
    assert_eq!(buf, subtree_data.serialize().unwrap());

    // partial range
    let mut buf = Vec::new();
    subtree_data
        .write_transactions_to_writer(&mut buf, 1, 3)
        .unwrap();

    let expected: Vec<u8> = txs[1..3].iter().flat_map(|t| t.serialize_bytes()).collect();
    assert_eq!(buf, expected);

    // error on missing transaction
    let partial = SubtreeData::new(&subtree);
    let mut buf = Vec::new();
    let err = partial
        .write_transactions_to_writer(&mut buf, 0, 4)
        .unwrap_err();
    assert!(matches!(err, Error::TransactionNil));
}

// TestReadTransactionsFromReader
#[test]
fn read_transactions_from_reader() {
    let (subtree, txs) = setup_subtree();
    let subtree_data = setup_data(&subtree, &txs);
    let serialized = subtree_data.serialize().unwrap();

    // read full range
    let mut data = SubtreeData::new(&subtree);
    let n = data
        .read_transactions_from_reader(&serialized[..], 0, 4)
        .unwrap();
    assert_eq!(n, 4);
    assert_eq!(data.txs, subtree_data.txs);

    // read partial range
    let partial_stream: Vec<u8> = txs[..2].iter().flat_map(|t| t.serialize_bytes()).collect();
    let mut data = SubtreeData::new(&subtree);
    let n = data
        .read_transactions_from_reader(&partial_stream[..], 0, 2)
        .unwrap();
    assert_eq!(n, 2);
    assert_eq!(data.txs[0], Some(txs[0].clone()));
    assert_eq!(data.txs[1], Some(txs[1].clone()));

    // read EOF gracefully: stream has fewer txs than the requested range
    let mut data = SubtreeData::new(&subtree);
    let n = data
        .read_transactions_from_reader(&partial_stream[..], 0, 4)
        .unwrap();
    assert_eq!(n, 2);
    assert!(data.txs[2].is_none());
}

// WriteTransactionChunk / ReadTransactionChunk
#[test]
fn transaction_chunks() {
    let (subtree, txs) = setup_subtree();

    let chunk: Vec<Option<Tx>> = txs.iter().cloned().map(Some).collect();

    let mut buf = Vec::new();
    write_transaction_chunk(&mut buf, &chunk).unwrap();

    let read_back = read_transaction_chunk(&buf[..], &subtree, 0, 4).unwrap();
    assert_eq!(read_back.len(), 4);

    for (a, b) in read_back.iter().zip(&txs) {
        assert_eq!(a, b);
    }

    // nil entries are skipped on write
    let with_gap = vec![Some(txs[0].clone()), None, Some(txs[1].clone())];
    let mut buf = Vec::new();
    write_transaction_chunk(&mut buf, &with_gap).unwrap();

    let expected: Vec<u8> = [&txs[0], &txs[1]]
        .iter()
        .flat_map(|t| t.serialize_bytes())
        .collect();
    assert_eq!(buf, expected);

    // count beyond the subtree end stops at the end
    let full: Vec<u8> = txs.iter().flat_map(|t| t.serialize_bytes()).collect();
    let read_back = read_transaction_chunk(&full[..], &subtree, 0, 100).unwrap();
    assert_eq!(read_back.len(), 4);
}

// ------------------------------------------------------------------
// SubtreeMeta (subtree_meta_test.go)
// ------------------------------------------------------------------

// TestNewSubtreeMeta
#[test]
fn new_subtree_meta() {
    let (subtree, _) = setup_subtree();

    let meta = SubtreeMeta::new(&subtree);

    assert_eq!(meta.tx_inpoints.len(), subtree.size());
    assert!(meta.tx_inpoints.iter().all(|p| p.is_none()));
}

// TestNewSubtreeMeta serialize errors: "missing parent tx hashes for node"
#[test]
fn meta_serialize_requires_all_set() {
    let (subtree, txs) = setup_subtree();

    let mut meta = SubtreeMeta::new(&subtree);
    meta.set_tx_inpoints_from_tx(&txs[0]).unwrap();
    // nodes 1..3 not set

    let err = meta.serialize().unwrap_err();
    assert!(matches!(err, Error::CannotSerializeSubtreeNotSet));
}

// TestNewSubtreeMetaFromBytes round trip ("with all set")
#[test]
fn meta_serialize_round_trip() {
    let (subtree, txs) = setup_subtree();

    let mut meta = SubtreeMeta::new(&subtree);
    for tx in &txs {
        meta.set_tx_inpoints_from_tx(tx).unwrap();
    }

    let serialized = meta.serialize().unwrap();

    let meta2 = SubtreeMeta::from_bytes(&subtree, &serialized).unwrap();

    assert_eq!(meta2.root_hash(), subtree.root_hash().unwrap());

    for i in 0..4 {
        assert_eq!(
            meta2.get_parent_tx_hashes(i).unwrap(),
            meta.get_parent_tx_hashes(i).unwrap()
        );
        assert_eq!(
            meta2.get_tx_inpoints(i).unwrap(),
            meta.get_tx_inpoints(i).unwrap()
        );
    }

    // the parent hash comes from the base tx's single input
    let expected_parent = txs[0].inputs[0].previous_tx_id;
    assert_eq!(meta2.get_parent_tx_hashes(0).unwrap(), &[expected_parent]);
}

// TestNewSubtreeMetaGetParentTxHashes "out of range"
#[test]
fn meta_get_parent_tx_hashes_out_of_range() {
    let (subtree, _) = setup_subtree();
    let meta = SubtreeMeta::new(&subtree);

    assert!(matches!(
        meta.get_parent_tx_hashes(100).unwrap_err(),
        Error::IndexOutOfRange
    ));
    assert!(matches!(
        meta.get_tx_inpoints(100).unwrap_err(),
        Error::IndexOutOfRange
    ));
}

// unset entry yields empty parents (Go's zero value returns nil)
#[test]
fn meta_unset_entry_is_empty() {
    let (subtree, _) = setup_subtree();
    let meta = SubtreeMeta::new(&subtree);

    assert_eq!(meta.get_parent_tx_hashes(0).unwrap(), &[] as &[Hash]);
    assert_eq!(meta.get_tx_inpoints(0).unwrap(), vec![]);
}

// TestMetaSetTxInpoints
#[test]
fn meta_set_tx_inpoints() {
    let (subtree, txs) = setup_subtree();

    let mut meta = SubtreeMeta::new(&subtree);

    // SetTxInpointsFromTx with a tx not in the subtree
    let stranger = tx_v(99);
    assert!(matches!(
        meta.set_tx_inpoints_from_tx(&stranger).unwrap_err(),
        Error::NodeNotFound
    ));

    // SetTxInpoints by index
    let inpoints = TxInpoints::from_tx(&txs[2]).unwrap();
    meta.set_tx_inpoints(2, inpoints.clone()).unwrap();
    assert_eq!(
        meta.get_parent_tx_hashes(2).unwrap(),
        inpoints.get_parent_tx_hashes()
    );

    // out of range
    assert!(matches!(
        meta.set_tx_inpoints(100, inpoints).unwrap_err(),
        Error::IndexOutOfRange
    ));
}

// TestNewSubtreeMetaFromBytesErrors "invalid bytes"
#[test]
fn meta_from_invalid_bytes() {
    let (subtree, _) = setup_subtree();

    assert!(SubtreeMeta::from_bytes(&subtree, &[1, 2, 3]).is_err());
}

// coinbase placeholder detection round trip
#[test]
fn coinbase_placeholder_tx_detection() {
    let mut placeholder = Tx::new();
    placeholder.version = 0xFFFF_FFFF;
    placeholder.lock_time = 0xFFFF_FFFF;

    assert!(is_coinbase_placeholder_tx(&placeholder));
    assert!(!is_coinbase_placeholder_tx(&tx_v(1)));
    assert!(!is_coinbase_placeholder_tx(&coinbase_tx()));
}
