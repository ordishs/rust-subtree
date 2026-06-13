//! Cross-language golden tests: fixtures in testdata/golden were generated
//! by the real go-subtree library (see testdata/generate/main.go). These
//! tests prove the Rust port produces byte-identical wire formats and
//! identical hashes.

use subtree::{
    get_merkle_proof_for_coinbase, Hash, Subtree, SubtreeData, SubtreeMeta, Tx, TxInpoints,
};

const BASE_TX_HEX: &str = "010000000000000000ef0158ef6d539bf88c850103fa127a92775af48dba580c36bbde4dc6d8b9da83256d050000006a47304402200ca69c5672d0e0471cd4ff1f9993f16103fc29b98f71e1a9760c828b22cae61c0220705e14aa6f3149130c3a6aa8387c51e4c80c6ae52297b2dabfd68423d717be4541210286dbe9cd647f83a4a6b29d2a2d3227a897a4904dc31769502cb013cbe5044dddffffffff8c2f6002000000001976a914308254c746057d189221c36418ba93337de33bc988ac03002d3101000000001976a91498cde576de501ceb5bb1962c6e49a4d1af17730788ac80969800000000001976a914eb7772212c334c0bdccee75c0369aa675fc21d2088ac706b9600000000001976a914a32f7eaae3afd5f73a2d6009b93f91aa11d16eef88ac00000000";

fn golden(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testdata/golden")
        .join(name);

    std::fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {path:?}: {e}"))
}

fn manifest() -> serde_json::Value {
    serde_json::from_slice(&golden("manifest.json")).unwrap()
}

/// The same deterministic hashes the Go generator uses:
/// chainhash.HashH([]byte{i, i >> 8}) (single SHA256).
fn gen_hashes(n: usize) -> Vec<Hash> {
    (0..n)
        .map(|i| Hash::sha256(&[i as u8, (i >> 8) as u8]))
        .collect()
}

/// Rebuilds the Go generator's 13-node subtree.
fn build_main_subtree() -> Subtree {
    let hashes = gen_hashes(13);

    let mut st = Subtree::new_tree(4).unwrap();
    for (i, h) in hashes.iter().enumerate() {
        st.add_node(*h, (i * 111 + 1) as u64, (i * 13 + 7) as u64)
            .unwrap();
    }

    st.add_conflicting_node(hashes[3]).unwrap();
    st.add_conflicting_node(hashes[7]).unwrap();

    st
}

fn tx_v(version: u32) -> Tx {
    let mut tx = Tx::from_bytes(&hex::decode(BASE_TX_HEX).unwrap()).unwrap();
    tx.version = version;

    tx
}

fn build_data_subtree() -> (Subtree, Vec<Tx>) {
    let txs: Vec<Tx> = (1..=4).map(tx_v).collect();

    let mut st = Subtree::new_tree(2).unwrap();
    for (i, tx) in txs.iter().enumerate() {
        st.add_node(tx.txid_chain_hash(), 111, (i + 1) as u64)
            .unwrap();
    }

    (st, txs)
}

#[test]
fn subtree_serialization_is_byte_identical_to_go() {
    let st = build_main_subtree();
    let m = manifest();

    // identical aggregate values
    assert_eq!(st.fees, m["subtree_fees"].as_u64().unwrap());
    assert_eq!(
        st.size_in_bytes,
        m["subtree_size_in_bytes"].as_u64().unwrap()
    );
    assert_eq!(st.height as u64, m["subtree_height"].as_u64().unwrap());

    // identical root hash
    assert_eq!(
        st.root_hash().unwrap().to_string(),
        m["subtree_root"].as_str().unwrap()
    );

    // byte-identical serialization in both directions
    assert_eq!(st.serialize().unwrap(), golden("subtree.bin"));
    assert_eq!(st.serialize_nodes().unwrap(), golden("subtree_nodes.bin"));
}

#[test]
fn subtree_deserializes_go_bytes() {
    let go_bytes = golden("subtree.bin");

    let st = Subtree::from_bytes(&go_bytes).unwrap();
    let m = manifest();

    assert_eq!(st.length(), 13);
    assert_eq!(st.fees, m["subtree_fees"].as_u64().unwrap());
    assert_eq!(
        st.root_hash().unwrap().to_string(),
        m["subtree_root"].as_str().unwrap()
    );
    assert_eq!(st.conflicting_nodes.len(), 2);

    // round trip back to the identical bytes
    assert_eq!(st.serialize().unwrap(), go_bytes);

    // the root is recomputable from the node data itself (not just read
    // back from the cached wire value): rebuild a fresh subtree from the
    // deserialized nodes and compare
    let mut rebuilt = Subtree::new_tree(4).unwrap();
    for node in st.nodes() {
        rebuilt.add_node(node.hash, node.fee, node.size_in_bytes).unwrap();
    }

    assert_eq!(
        rebuilt.root_hash().unwrap().to_string(),
        m["subtree_root"].as_str().unwrap()
    );
}

#[test]
fn merkle_proofs_match_go() {
    let st = build_main_subtree();
    let m = manifest();

    for index in [0usize, 5, 12] {
        let proof = st.get_merkle_proof(index).unwrap();
        let expected: Vec<String> = m["merkle_proofs"][index.to_string()]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();

        let actual: Vec<String> = proof.iter().map(|p| p.to_string()).collect();

        assert_eq!(actual, expected, "merkle proof for index {index}");
    }
}

#[test]
fn padded_root_matches_go() {
    let st = build_main_subtree();
    let m = manifest();

    let padded = st.root_hash_padded(6).unwrap().unwrap();

    assert_eq!(
        padded.to_string(),
        m["subtree_root_padded_6"].as_str().unwrap()
    );
}

#[test]
fn coinbase_proof_matches_go() {
    let hashes = gen_hashes(8);

    let mut st1 = Subtree::new_tree(2).unwrap();
    let mut st2 = Subtree::new_tree(2).unwrap();

    for i in 0..4 {
        st1.add_node(hashes[i], (i + 10) as u64, 0).unwrap();
        st2.add_node(hashes[i + 4], (i + 20) as u64, 0).unwrap();
    }

    let proof = get_merkle_proof_for_coinbase(&[&st1, &st2]).unwrap();
    let m = manifest();

    let expected: Vec<String> = m["coinbase_proof"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();

    let actual: Vec<String> = proof.iter().map(|p| p.to_string()).collect();

    assert_eq!(actual, expected);
}

#[test]
fn tx_parsing_and_txid_match_go() {
    let tx = tx_v(1);
    let m = manifest();

    assert_eq!(tx.txid(), m["base_txid"].as_str().unwrap());

    let expected_txids: Vec<String> = m["data_txids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();

    for (i, expected) in expected_txids.iter().enumerate() {
        assert_eq!(&tx_v((i + 1) as u32).txid(), expected, "txid of version {}", i + 1);
    }
}

#[test]
fn tx_inpoints_are_byte_identical_to_go() {
    let hashes = gen_hashes(2);

    // the same packed inpoints the generator built
    let p = TxInpoints::from_packed(vec![hashes[0], hashes[1]], vec![2, 0, 5, 1, 3]);

    let go_bytes = golden("inpoints.bin");
    assert_eq!(p.serialize().unwrap(), go_bytes);

    // and they deserialize from the Go bytes to the same structure
    let p2 = TxInpoints::from_bytes(&go_bytes).unwrap();
    assert_eq!(p2.parent_tx_hashes, p.parent_tx_hashes);
    assert_eq!(p2.get_parent_vouts_at_index(0).unwrap(), &[0, 5]);
    assert_eq!(p2.get_parent_vouts_at_index(1).unwrap(), &[3]);
    assert_eq!(p2.serialize().unwrap(), go_bytes);

    // inpoints derived from the base tx
    let p_tx = TxInpoints::from_tx(&tx_v(1)).unwrap();
    assert_eq!(p_tx.serialize().unwrap(), golden("inpoints_tx.bin"));
}

#[test]
fn subtree_data_is_byte_identical_to_go() {
    let (st, txs) = build_data_subtree();
    let m = manifest();

    assert_eq!(
        st.root_hash().unwrap().to_string(),
        m["data_subtree_root"].as_str().unwrap()
    );

    let mut sd = SubtreeData::new(&st);
    for (i, tx) in txs.iter().enumerate() {
        sd.add_tx(tx.clone(), i).unwrap();
    }

    let go_bytes = golden("data.bin");
    assert_eq!(sd.serialize().unwrap(), go_bytes);

    // parse the Go bytes back, validating against the subtree
    let sd2 = SubtreeData::from_bytes(&st, &go_bytes).unwrap();
    assert!(sd2.txs.iter().all(|t| t.is_some()));
    assert_eq!(sd2.serialize().unwrap(), go_bytes);
}

#[test]
fn subtree_meta_is_byte_identical_to_go() {
    let (st, txs) = build_data_subtree();

    let mut sm = SubtreeMeta::new(&st);
    for tx in &txs {
        sm.set_tx_inpoints_from_tx(tx).unwrap();
    }

    let go_bytes = golden("meta.bin");
    assert_eq!(sm.serialize().unwrap(), go_bytes);

    // parse the Go bytes back
    let sm2 = SubtreeMeta::from_bytes(&st, &go_bytes).unwrap();
    assert_eq!(sm2.root_hash(), st.root_hash().unwrap());

    for i in 0..4 {
        assert_eq!(
            sm2.get_parent_tx_hashes(i).unwrap(),
            sm.get_parent_tx_hashes(i).unwrap()
        );
    }

    let mut sm2 = sm2;
    assert_eq!(sm2.serialize().unwrap(), go_bytes);
}

#[test]
fn coinbase_led_subtree_is_byte_identical_to_go() {
    let hashes = gen_hashes(3);

    let mut st = Subtree::new_tree(2).unwrap();
    st.add_coinbase_node().unwrap();
    for (i, h) in hashes.iter().enumerate() {
        st.add_node(*h, (i + 1) as u64, (i + 1) as u64).unwrap();
    }

    let m = manifest();
    assert_eq!(
        st.root_hash().unwrap().to_string(),
        m["coinbase_subtree_root"].as_str().unwrap()
    );

    let go_bytes = golden("subtree_coinbase.bin");
    assert_eq!(st.serialize().unwrap(), go_bytes);

    let st2 = Subtree::from_bytes(&go_bytes).unwrap();
    assert_eq!(st2.serialize().unwrap(), go_bytes);
}
