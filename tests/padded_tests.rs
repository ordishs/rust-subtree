//! Port of go-subtree's subtree_padded_test.go (RootHashPadded).

use subtree::{Error, Hash, Subtree};

fn h(s: &str) -> Hash {
    Hash::from_hex(s).unwrap()
}

fn lift_once(root: Hash) -> Hash {
    let mut buf = [0u8; 64];
    buf[..32].copy_from_slice(root.as_ref());
    buf[32..].copy_from_slice(root.as_ref());

    Hash::double_sha256(&buf)
}

// TestRootHashPadded_LiftsTwoLeafSubtreeToHeightEight
#[test]
fn lifts_two_leaf_subtree_to_height_eight() {
    let mut st = Subtree::new_tree_by_leaf_count(256).unwrap();

    st.add_node(
        h("97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115"),
        0,
        0,
    )
    .unwrap();
    st.add_node(
        h("7ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d"),
        0,
        0,
    )
    .unwrap();

    let lifted = st.root_hash_padded(8).unwrap().unwrap();

    let mut expected = st.root_hash().unwrap();
    for _ in 0..7 {
        expected = lift_once(expected);
    }

    assert_eq!(lifted, expected);
}

// TestRootHashPadded_NoLiftWhenAlreadyAtTargetHeight
#[test]
fn no_lift_when_already_at_target_height() {
    let mut st = Subtree::new_tree_by_leaf_count(4).unwrap();

    for i in 0..4u8 {
        st.add_node(Hash::sha256(&[i]), 0, 0).unwrap();
    }

    let padded = st.root_hash_padded(2).unwrap().unwrap();

    assert_eq!(padded, st.root_hash().unwrap());
}

// TestRootHashPadded_EmptySubtreeReturnsNil
#[test]
fn empty_subtree_returns_none() {
    let st = Subtree::new_tree_by_leaf_count(4).unwrap();

    assert!(st.root_hash_padded(2).unwrap().is_none());
}

// TestRootHashPadded_AcceptsNonPowerOfTwoLeafCount
#[test]
fn accepts_non_power_of_two_leaf_count() {
    let mut st = Subtree::new_incomplete_tree_by_leaf_count(3).unwrap();

    st.add_node(Hash::sha256(&[0x01]), 0, 0).unwrap();
    st.add_node(Hash::sha256(&[0x02]), 0, 0).unwrap();
    st.add_node(Hash::sha256(&[0x03]), 0, 0).unwrap();

    // ceil(log2(3)) == 2, so the natural root already sits at height 2.
    let padded = st.root_hash_padded(2).unwrap().unwrap();
    assert_eq!(padded, st.root_hash().unwrap());

    // Lifting one level above the natural height should self-hash once.
    let lifted = st.root_hash_padded(3).unwrap().unwrap();
    assert_eq!(lifted, lift_once(st.root_hash().unwrap()));
}

// TestRootHashPadded_TargetHeightTooSmallErrors
#[test]
fn target_height_too_small_errors() {
    let mut st = Subtree::new_tree_by_leaf_count(4).unwrap();

    for i in 0..4u8 {
        st.add_node(Hash::sha256(&[i]), 0, 0).unwrap();
    }

    assert!(matches!(
        st.root_hash_padded(1).unwrap_err(),
        Error::TargetHeightTooSmall
    ));
}

// TestRootHashPadded_MatchesBigTreeRoot
#[test]
fn matches_big_tree_root() {
    let mut big_tree = Subtree::new_tree_by_leaf_count(16).unwrap();

    let hashes: Vec<Hash> = (0..10u8).map(|i| Hash::sha256(&[i + 1])).collect();
    for hash in &hashes {
        big_tree.add_node(*hash, 0, 0).unwrap();
    }

    let mut left = Subtree::new_tree_by_leaf_count(8).unwrap();
    for hash in &hashes[..8] {
        left.add_node(*hash, 0, 0).unwrap();
    }

    let mut right = Subtree::new_tree_by_leaf_count(8).unwrap();
    for hash in &hashes[8..10] {
        right.add_node(*hash, 0, 0).unwrap();
    }

    let left_root = left.root_hash_padded(3).unwrap().unwrap();
    let right_root = right.root_hash_padded(3).unwrap().unwrap();

    let mut top = Subtree::new_tree_by_leaf_count(2).unwrap();
    top.add_node(left_root, 0, 0).unwrap();
    top.add_node(right_root, 0, 0).unwrap();

    assert_eq!(top.root_hash().unwrap(), big_tree.root_hash().unwrap());
}

// TestRootHashPadded_MatchesBitcoinRootAt258Txs
#[test]
fn matches_bitcoin_root_at_258_txs() {
    const TOTAL_TXS: usize = 258;
    const SUBTREE_CAPACITY: usize = 256;

    let tx_hashes: Vec<Hash> = (0..TOTAL_TXS)
        .map(|i| Hash::sha256(&[i as u8, (i >> 8) as u8]))
        .collect();

    let mut tree1 = Subtree::new_incomplete_tree_by_leaf_count(TOTAL_TXS).unwrap();
    for hash in &tx_hashes {
        tree1.add_node(*hash, 0, 0).unwrap();
    }
    let bitcoin_root = tree1.root_hash().unwrap();

    let mut tree2 = Subtree::new_tree_by_leaf_count(SUBTREE_CAPACITY).unwrap();
    for hash in &tx_hashes[..SUBTREE_CAPACITY] {
        tree2.add_node(*hash, 0, 0).unwrap();
    }

    let mut tree3 = Subtree::new_tree_by_leaf_count(SUBTREE_CAPACITY).unwrap();
    tree3.add_node(tx_hashes[256], 0, 0).unwrap();
    tree3.add_node(tx_hashes[257], 0, 0).unwrap();
    let tree3_root = tree3.root_hash_padded(tree2.height).unwrap().unwrap();

    let mut tree4 = Subtree::new_tree_by_leaf_count(2).unwrap();
    tree4.add_node(tree2.root_hash().unwrap(), 0, 0).unwrap();
    tree4.add_node(tree3_root, 0, 0).unwrap();

    assert_eq!(tree4.root_hash().unwrap(), bitcoin_root);
}

// TestRootHashPadded_MatchesFlatTreeForNonPowerOfTwoFinal
#[test]
fn matches_flat_tree_for_non_power_of_two_final() {
    const SUBTREE_SIZE: usize = 32;

    for r in [1, 2, 3, 5, 6, 7, 9, 11, 13, 15, 17, 21, 23, 27, 31usize] {
        let total_txs = SUBTREE_SIZE + r;

        let tx_hashes: Vec<Hash> = (0..total_txs)
            .map(|i| Hash::sha256(&[i as u8, (i >> 8) as u8]))
            .collect();

        let mut reference = Subtree::new_incomplete_tree_by_leaf_count(total_txs).unwrap();
        for hash in &tx_hashes {
            reference.add_node(*hash, 0, 0).unwrap();
        }
        let reference_root = reference.root_hash().unwrap();

        let mut left = Subtree::new_tree_by_leaf_count(SUBTREE_SIZE).unwrap();
        for hash in &tx_hashes[..SUBTREE_SIZE] {
            left.add_node(*hash, 0, 0).unwrap();
        }

        let mut right = Subtree::new_incomplete_tree_by_leaf_count(r).unwrap();
        for hash in &tx_hashes[SUBTREE_SIZE..] {
            right.add_node(*hash, 0, 0).unwrap();
        }
        assert_eq!(right.length(), r);

        let right_lifted = right.root_hash_padded(left.height).unwrap().unwrap();

        let mut top = Subtree::new_tree_by_leaf_count(2).unwrap();
        top.add_node(left.root_hash().unwrap(), 0, 0).unwrap();
        top.add_node(right_lifted, 0, 0).unwrap();

        assert_eq!(
            top.root_hash().unwrap(),
            reference_root,
            "composed root must equal canonical flat root for r={r}"
        );
    }
}
