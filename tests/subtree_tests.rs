//! Port of go-subtree's subtree_test.go.

use subtree::{
    build_merkle_tree_store_from_bytes, deserialize_nodes_from_reader,
    deserialize_subtree_conflicting_from_reader, Error, Hash, Node, Subtree, TxMap,
    COINBASE_PLACEHOLDER_HASH, HASH_SIZE,
};

fn h(s: &str) -> Hash {
    Hash::from_hex(s).unwrap()
}

fn four_hashes() -> [Hash; 4] {
    [
        h("8c14f0db3df150123e6f3dbbf30f8b955a8249b62ac1d1ff16284aefa3d06d87"),
        h("fff2525b8931402dd09222c50775608f75787bd2b87e56995a7bdd30f79702c4"),
        h("6359f0868171b1d194cbee1af2f16ea598ae8fad666d9b012c8ed2b79a236ec4"),
        h("e9a66845e05d5abc0ad04ec80f774a7e585c6e8db975962d069a522137b80c1d"),
    ]
}

fn get_subtree() -> Subtree {
    let mut st = Subtree::new_tree(2).unwrap();

    for hash in four_hashes() {
        st.add_node(hash, 111, 0).unwrap();
    }

    st
}

// TestNewTree
#[test]
fn new_tree() {
    assert!(matches!(
        Subtree::new_tree_by_leaf_count(123).unwrap_err(),
        Error::NotPowerOfTwo
    ));

    let st = Subtree::new_tree(20).unwrap();
    assert_eq!(st.size(), 1_048_576);
}

// TestNewIncompleteTreeByLeafCount
#[test]
fn new_incomplete_tree_by_leaf_count() {
    assert!(Subtree::new_incomplete_tree_by_leaf_count(0).is_err());

    let st = Subtree::new_incomplete_tree_by_leaf_count(20).unwrap();
    assert_eq!(st.size(), 32);
}

// TestRootHash
#[test]
fn root_hash() {
    let mut st = Subtree::new_tree(2).unwrap();
    assert_eq!(st.size(), 4);

    st.add_node(
        h("97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115"),
        111,
        0,
    )
    .unwrap();
    st.add_node(
        h("7ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d"),
        111,
        0,
    )
    .unwrap();
    st.add_node(
        h("3070fb937289e24720c827cbc24f3fce5c361cd7e174392a700a9f42051609e0"),
        111,
        0,
    )
    .unwrap();
    st.add_node(
        h("d3cde0ab7142cc99acb31c5b5e1e941faed1c5cf5f8b63ed663972845d663487"),
        111,
        0,
    )
    .unwrap();

    assert_eq!(
        st.root_hash().unwrap().to_string(),
        "b47df6aa4fe0a1d3841c635444be4e33eb8cdc2f2e929ced06d0a8454fb28225"
    );
}

// TestRootHashWithReplaceRootNode
#[test]
fn root_hash_with_replace_root_node() {
    // empty tree
    let st = Subtree::new_tree(2).unwrap();
    assert!(st.root_hash().is_none());

    // replace with 0 nodes
    let st = Subtree::new_tree(2).unwrap();
    let hash1 = h("97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115");

    let root2 = st.root_hash_with_replace_root_node(&hash1, 111, 0).unwrap();
    assert_eq!(
        root2.to_string(),
        "97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115"
    );

    // replace with only 1 node (coinbase placeholder)
    let mut st = Subtree::new_tree(2).unwrap();
    st.add_coinbase_node().unwrap();

    assert_eq!(
        st.root_hash().unwrap().to_string(),
        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
    );

    let root2 = st.root_hash_with_replace_root_node(&hash1, 111, 0).unwrap();
    assert_eq!(
        root2.to_string(),
        "97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115"
    );

    // root hash with replace root node (4 nodes)
    let mut st = Subtree::new_tree(2).unwrap();
    st.add_node(hash1, 111, 0).unwrap();
    st.add_node(
        h("7ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d"),
        111,
        0,
    )
    .unwrap();
    st.add_node(
        h("3070fb937289e24720c827cbc24f3fce5c361cd7e174392a700a9f42051609e0"),
        111,
        0,
    )
    .unwrap();
    let hash4 = h("d3cde0ab7142cc99acb31c5b5e1e941faed1c5cf5f8b63ed663972845d663487");
    st.add_node(hash4, 111, 0).unwrap();

    assert_eq!(
        st.root_hash().unwrap().to_string(),
        "b47df6aa4fe0a1d3841c635444be4e33eb8cdc2f2e929ced06d0a8454fb28225"
    );

    let root2 = st.root_hash_with_replace_root_node(&hash4, 111, 0).unwrap();
    assert_eq!(
        root2.to_string(),
        "dfec71cf72403643187e9e02d7c436e87251fa098cffa54d182022153da3d09a"
    );

    // the original subtree is untouched
    assert_eq!(
        st.root_hash().unwrap().to_string(),
        "b47df6aa4fe0a1d3841c635444be4e33eb8cdc2f2e929ced06d0a8454fb28225"
    );
}

// TestRootHashSimon
#[test]
fn root_hash_simon() {
    let mut st = Subtree::new_tree(2).unwrap();

    for hash in four_hashes() {
        st.add_node(hash, 111, 0).unwrap();
    }

    assert_eq!(
        st.root_hash().unwrap().to_string(),
        "f3e94742aca4b5ef85488dc37c06c3282295ffec960994b2c0d5ac2a25a95766"
    );
}

// TestTwoTransactions
#[test]
fn two_transactions() {
    let mut st = Subtree::new_tree(1).unwrap();
    assert_eq!(st.size(), 2);

    st.add_node(
        h("de2c2e8628ab837ceff3de0217083d9d5feb71f758a5d083ada0b33a36e1b30e"),
        111,
        0,
    )
    .unwrap();
    st.add_node(
        h("89878bfd69fba52876e5217faec126fc6a20b1845865d4038c12f03200793f48"),
        111,
        0,
    )
    .unwrap();

    assert_eq!(
        st.root_hash().unwrap().to_string(),
        "7a059188283323a2ef0e02dd9f8ba1ac550f94646290d0a52a586e5426c956c5"
    );
}

// TestGetMap / TestDifference
#[test]
fn get_map_and_difference() {
    let st1 = get_subtree();
    let [hash1, hash2, hash3, hash4] = four_hashes();

    let mut st2 = Subtree::new_tree(2).unwrap();
    st2.add_node(hash3, 113, 0).unwrap();
    st2.add_node(hash4, 114, 0).unwrap();

    let st2_map = st2.get_map().unwrap();
    assert_eq!(st2_map.length(), 2);
    assert!(st2_map.exists(&hash3));
    assert_eq!(st2_map.get(&hash4), Some(1));

    let diff = st1.difference(&st2_map).unwrap();

    assert_eq!(diff.len(), 2);
    assert_eq!(diff[0].hash, hash1);
    assert_eq!(diff[1].hash, hash2);
}

// TestSubtreeGetMerkleProof
#[test]
fn get_merkle_proof() {
    let mut st = Subtree::new_tree(3).unwrap();
    assert_eq!(st.size(), 8);

    let tx_ids = [
        "4634057867994ae379e82b408cc9eb145a6e921b95ca38f2ced7eb880685a290",
        "7f87fe1100963977975cef49344e442b4fa3dd9d41de19bc94609c100210ca05",
        "a28c1021f07263101f5a5052c6a7bdc970ac1d0ab09d8d20aa7a4a61ad9d6597",
        "dcd31c71368f757f65105d68ee1a2e5598db84900e28dabecba23651c5cda468",
        "7bac32882547cbb540914f48c6ac99ac682ef001c3aa3d4dcdb5951c8db79678",
        "67c0f4eb336057ecdf940497a75fcbd1a131e981edf568b54eed2f944889e441",
    ];

    for tx_id in tx_ids {
        st.add_node(h(tx_id), 101, 0).unwrap();
    }

    let proof = st.get_merkle_proof(1).unwrap();
    assert_eq!(proof.len(), 3);
    assert_eq!(
        proof[0].to_string(),
        "4634057867994ae379e82b408cc9eb145a6e921b95ca38f2ced7eb880685a290"
    );
    assert_eq!(
        proof[1].to_string(),
        "a9e6413abb02b534ff5250cbabdc673480656d0e053cfd23fd010241d5e045f2"
    );
    assert_eq!(
        proof[2].to_string(),
        "63fd0f07ff87223f688d0809f46a8118f185bab04d300406513acdc8832bad5e"
    );
    assert_eq!(
        st.root_hash().unwrap().to_string(),
        "68e239fc6684a224142add79ebed60569baedf667c6be03a5f8719aba44a488b"
    );

    let proof = st.get_merkle_proof(4).unwrap();
    assert_eq!(proof.len(), 3);
    assert_eq!(
        proof[0].to_string(),
        "67c0f4eb336057ecdf940497a75fcbd1a131e981edf568b54eed2f944889e441"
    );
    assert_eq!(
        proof[1].to_string(),
        "e2a6065233b307b77a5f73f9f27843d42e48d5e061567416b4508517ef2dd452"
    );
    assert_eq!(
        proof[2].to_string(),
        "bfd8a13a5cb1ba128319ee95e09a7e2ff67a52d0c9af8485bfffae737e32d6bf"
    );

    assert!(matches!(
        st.get_merkle_proof(6).unwrap_err(),
        Error::IndexOutOfRange
    ));
}

// TestSubtreeSerialize "Serialize"
#[test]
fn serialize_round_trip() {
    let st = get_subtree();

    let serialized = st.serialize().unwrap();

    let new_subtree = Subtree::from_bytes(&serialized).unwrap();

    assert_eq!(st.fees, new_subtree.fees);
    assert_eq!(st.size(), new_subtree.size());
    assert_eq!(st.root_hash(), new_subtree.root_hash());
    assert_eq!(st.nodes().len(), new_subtree.nodes().len());

    for (a, b) in st.nodes().iter().zip(new_subtree.nodes()) {
        assert_eq!(a.hash, b.hash);
        assert_eq!(a.fee, b.fee);
    }

    // byte-stable re-serialization
    assert_eq!(new_subtree.serialize().unwrap(), serialized);
}

// TestSubtreeSerialize "Serialize nodes"
#[test]
fn serialize_nodes() {
    let st = get_subtree();
    let hashes = four_hashes();

    let subtree_bytes = st.serialize_nodes().unwrap();

    assert_eq!(subtree_bytes.len(), HASH_SIZE * 4);

    for (i, hash) in hashes.iter().enumerate() {
        assert_eq!(
            &subtree_bytes[i * HASH_SIZE..(i + 1) * HASH_SIZE],
            hash.as_ref()
        );
    }
}

// TestSubtreeSerialize "DeserializeNodes with reader"
#[test]
fn deserialize_nodes_with_reader() {
    let st = get_subtree();
    let serialized = st.serialize().unwrap();

    let subtree_bytes = deserialize_nodes_from_reader(&serialized[..]).unwrap();

    assert_eq!(subtree_bytes.len(), HASH_SIZE * 4);

    for (i, node) in st.nodes().iter().enumerate() {
        assert_eq!(
            &subtree_bytes[i * HASH_SIZE..(i + 1) * HASH_SIZE],
            node.hash.as_ref()
        );
    }
}

// TestSubtreeSerialize "Serialize with conflicting"
#[test]
fn serialize_with_conflicting() {
    let mut st = get_subtree();
    let [_, _, hash3, hash4] = four_hashes();

    st.add_conflicting_node(hash3).unwrap();
    st.add_conflicting_node(hash4).unwrap();

    let serialized = st.serialize().unwrap();

    let new_subtree = Subtree::from_bytes(&serialized).unwrap();

    assert_eq!(st.fees, new_subtree.fees);
    assert_eq!(st.root_hash(), new_subtree.root_hash());
    assert_eq!(new_subtree.conflicting_nodes, st.conflicting_nodes);

    let conflicting = deserialize_subtree_conflicting_from_reader(&serialized[..]).unwrap();
    assert_eq!(conflicting, st.conflicting_nodes);
}

// AddConflictingNode error cases
#[test]
fn add_conflicting_node_validations() {
    let mut st = get_subtree();
    let [hash1, ..] = four_hashes();

    // not in subtree
    let err = st.add_conflicting_node(Hash([9u8; 32])).unwrap_err();
    assert!(matches!(err, Error::ConflictingNodeNotInSubtree));

    // adding twice is idempotent
    st.add_conflicting_node(hash1).unwrap();
    st.add_conflicting_node(hash1).unwrap();
    assert_eq!(st.conflicting_nodes.len(), 1);
}

// TestDuplicate
#[test]
fn duplicate() {
    let st = get_subtree();

    let new_subtree = st.duplicate();

    assert_eq!(st.fees, new_subtree.fees);
    assert_eq!(st.size(), new_subtree.size());
    assert_eq!(st.root_hash(), new_subtree.root_hash());
    assert_eq!(st.nodes(), new_subtree.nodes());

    // Clone - not same root hash after replacing the root node
    let mut new_subtree = st.duplicate();
    let [_, _, _, hash4] = four_hashes();
    new_subtree.replace_root_node(&hash4, 111, 0);

    assert_ne!(st.root_hash(), new_subtree.root_hash());
}

// TestSubtreeNodeIndex
#[test]
fn node_index() {
    let hash1 = Hash([1; 32]);
    let hash2 = Hash([2; 32]);
    let hash3 = Hash([3; 32]);

    // existing node
    let mut st = Subtree::new_tree(4).unwrap();
    st.add_node(hash1, 111, 1).unwrap();
    st.add_node(hash2, 112, 2).unwrap();

    assert_eq!(st.node_index(&hash1), Some(0));
    assert_eq!(st.node_index(&hash2), Some(1));

    // non-existing node
    assert_eq!(st.node_index(&hash3), None);
    assert!(!st.has_node(&hash3));
    assert!(st.has_node(&hash2));
    assert!(matches!(st.get_node(&hash3), Err(Error::NodeNotFound)));
    assert_eq!(st.get_node(&hash1).unwrap().fee, 111);

    // index stays correct for nodes added after the map was built
    let h4 = Hash([4; 32]);
    st.add_node(h4, 113, 3).unwrap();
    assert_eq!(st.node_index(&h4), Some(2));

    // remove existing node
    st.remove_node_at_index(0).unwrap();
    assert_eq!(st.length(), 2);
    assert_eq!(st.nodes()[0].hash, hash2);
    assert_eq!(st.node_index(&hash1), None);

    // remove non-existing node
    let mut st = Subtree::new_tree(4).unwrap();
    assert!(matches!(
        st.remove_node_at_index(0).unwrap_err(),
        Error::IndexOutOfRange
    ));
}

// TestAddNode (AddSubtreeNode behaviors)
#[test]
fn add_subtree_node_behaviors() {
    // successfully add node to empty subtree
    let mut st = Subtree::new_tree(1).unwrap();
    let hash = h("97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115");

    st.add_subtree_node(Node {
        hash,
        fee: 1000,
        size_in_bytes: 250,
    })
    .unwrap();

    assert_eq!(st.length(), 1);
    assert_eq!(st.nodes()[0].hash, hash);
    assert_eq!(st.fees, 1000);
    assert_eq!(st.size_in_bytes, 250);

    // successfully add multiple nodes
    let hash2 = h("7ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d");
    st.add_subtree_node(Node {
        hash: hash2,
        fee: 2000,
        size_in_bytes: 500,
    })
    .unwrap();

    assert_eq!(st.length(), 2);
    assert_eq!(st.fees, 3000);
    assert_eq!(st.size_in_bytes, 750);
    assert!(st.is_complete());

    // error when subtree is full
    let hash3 = h("3070fb937289e24720c827cbc24f3fce5c361cd7e174392a700a9f42051609e0");
    let err = st
        .add_subtree_node(Node {
            hash: hash3,
            fee: 3000,
            size_in_bytes: 750,
        })
        .unwrap_err();
    assert_eq!(err.to_string(), "subtree is full");
    assert_eq!(st.length(), 2);

    // error when adding coinbase placeholder
    let mut st = Subtree::new_tree(1).unwrap();
    let err = st
        .add_subtree_node(Node {
            hash: COINBASE_PLACEHOLDER_HASH,
            fee: 0,
            size_in_bytes: 0,
        })
        .unwrap_err();
    assert!(matches!(err, Error::CoinbasePlaceholderMisuse));
    assert_eq!(st.length(), 0);

    // ... but the unchecked variant (Go's AddSubtreeNodeWithoutLock) allows it
    st.add_subtree_node_unchecked(Node {
        hash: COINBASE_PLACEHOLDER_HASH,
        fee: 0,
        size_in_bytes: 0,
    })
    .unwrap();
    assert_eq!(st.length(), 1);
}

// AddCoinbaseNode behaviors
#[test]
fn add_coinbase_node() {
    let mut st = Subtree::new_tree(2).unwrap();

    st.add_coinbase_node().unwrap();
    assert_eq!(st.nodes()[0].hash, COINBASE_PLACEHOLDER_HASH);

    // must be empty
    let err = st.add_coinbase_node().unwrap_err();
    assert!(matches!(err, Error::SubtreeNotEmpty));

    // AddNode rejects the placeholder hash
    let mut st = Subtree::new_tree(2).unwrap();
    let err = st
        .add_node(COINBASE_PLACEHOLDER_HASH, 0, 0)
        .unwrap_err();
    assert!(matches!(err, Error::CoinbasePlaceholderMisuse));
}

// TestBuildMerkleTreeStoreFromBytes "complete tree"
#[test]
fn build_merkle_tree_store_complete() {
    let hashes = [
        "97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115",
        "7ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d",
        "3070fb937289e24720c827cbc24f3fce5c361cd7e174392a700a9f42051609e0",
        "d3cde0ab7142cc99acb31c5b5e1e941faed1c5cf5f8b63ed663972845d663487",
        "87af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115",
        "6ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d",
        "2070fb937289e24720c827cbc24f3fce5c361cd7e174392a700a9f42051609e0",
        "c3cde0ab7142cc99acb31c5b5e1e941faed1c5cf5f8b63ed663972845d663487",
    ];

    let mut st = Subtree::new_tree_by_leaf_count(8).unwrap();
    for hash in hashes {
        st.add_node(h(hash), 111, 0).unwrap();
    }

    let merkle_store = build_merkle_tree_store_from_bytes(st.nodes()).unwrap();

    let expected = [
        "2207df31366e6fdd96a7ef3286278422c1c6dd3d74c3f85bbcfee82a8d31da25",
        "c32db78e5f8437648888713982ea3d49628dbde0b4b48857147f793b55d26f09",
        "4cfd8f882dc64dd7a123d545785bd2670c981493ea85ec058e6428cb95f04fa7",
        "0bb2f84f4071e1a04f61bb04a10dc17affcf7fd558945a3a31b1d1f0fb6ec121",
        "b47df6aa4fe0a1d3841c635444be4e33eb8cdc2f2e929ced06d0a8454fb28225",
        "1e3cfb94c292e8fc2ac692c4c4db4ea73784978ff47424668233a7f491e218a3",
        "86867b9f3e7dcb4bdf5b5cc99322122fe492bc466621f3709d4e389e7e14c16c",
    ];

    let actual: Vec<String> = merkle_store.iter().map(|m| m.to_string()).collect();
    assert_eq!(actual, expected);
}

// TestBuildMerkleTreeStoreFromBytes "incomplete tree"
#[test]
fn build_merkle_tree_store_incomplete() {
    let tx_ids = [
        "4634057867994ae379e82b408cc9eb145a6e921b95ca38f2ced7eb880685a290",
        "7f87fe1100963977975cef49344e442b4fa3dd9d41de19bc94609c100210ca05",
        "a28c1021f07263101f5a5052c6a7bdc970ac1d0ab09d8d20aa7a4a61ad9d6597",
        "dcd31c71368f757f65105d68ee1a2e5598db84900e28dabecba23651c5cda468",
        "7bac32882547cbb540914f48c6ac99ac682ef001c3aa3d4dcdb5951c8db79678",
        "67c0f4eb336057ecdf940497a75fcbd1a131e981edf568b54eed2f944889e441",
    ];

    let mut st = Subtree::new_tree_by_leaf_count(8).unwrap();
    for tx_id in tx_ids {
        st.add_node(h(tx_id), 101, 0).unwrap();
    }

    let merkle_store = build_merkle_tree_store_from_bytes(st.nodes()).unwrap();

    let expected = [
        "dc9ab938cd3124ad36e90c30bcb02256eb73eb62dc657d93e89a0a29f323c3c7",
        "a9e6413abb02b534ff5250cbabdc673480656d0e053cfd23fd010241d5e045f2",
        "e2a6065233b307b77a5f73f9f27843d42e48d5e061567416b4508517ef2dd452",
        "",
        "bfd8a13a5cb1ba128319ee95e09a7e2ff67a52d0c9af8485bfffae737e32d6bf",
        "63fd0f07ff87223f688d0809f46a8118f185bab04d300406513acdc8832bad5e",
        "68e239fc6684a224142add79ebed60569baedf667c6be03a5f8719aba44a488b",
    ];

    let actual: Vec<String> = merkle_store
        .iter()
        .map(|m| {
            if *m == Hash::ZERO {
                String::new()
            } else {
                m.to_string()
            }
        })
        .collect();
    assert_eq!(actual, expected);
}

// TestBuildMerkleTreeStoreFromBytes "incomplete tree 2"
#[test]
fn build_merkle_tree_store_incomplete_2() {
    let hashes = [
        "97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115",
        "7ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d",
        "3070fb937289e24720c827cbc24f3fce5c361cd7e174392a700a9f42051609e0",
        "d3cde0ab7142cc99acb31c5b5e1e941faed1c5cf5f8b63ed663972845d663487",
        "87af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115",
    ];

    let mut st = Subtree::new_tree_by_leaf_count(8).unwrap();
    for hash in hashes {
        st.add_node(h(hash), 111, 0).unwrap();
    }

    let merkle_store = build_merkle_tree_store_from_bytes(st.nodes()).unwrap();

    let expected = [
        "2207df31366e6fdd96a7ef3286278422c1c6dd3d74c3f85bbcfee82a8d31da25",
        "c32db78e5f8437648888713982ea3d49628dbde0b4b48857147f793b55d26f09",
        "61a34fe6c63b5276e042a10a559e9ee9bb785f7b40f753fefdf0fe615d8a6be1",
        "",
        "b47df6aa4fe0a1d3841c635444be4e33eb8cdc2f2e929ced06d0a8454fb28225",
        "95d960d5691c5a92beb94501d0f775dbc161e6fe1c6ca420e158ef22f25320cb",
        "e641bf2a1c0a2298d628ad70e25976cbda419e825eeb21d854976d6f93192a24",
    ];

    let actual: Vec<String> = merkle_store
        .iter()
        .map(|m| {
            if *m == Hash::ZERO {
                String::new()
            } else {
                m.to_string()
            }
        })
        .collect();
    assert_eq!(actual, expected);
}

// ReleaseNodes / allocator round trip
#[test]
fn release_nodes_and_allocator() {
    let st = get_subtree();
    let serialized = st.serialize().unwrap();

    // deserialize with a pooled buffer
    let pool_buf: Vec<Node> = Vec::with_capacity(64);
    let mut st2 =
        Subtree::from_reader_with_allocator(&serialized[..], Some(move |_n: usize| pool_buf))
            .unwrap();

    assert_eq!(st2.length(), 4);
    assert_eq!(st2.root_hash(), st.root_hash());

    // release the nodes back to the pool
    let released = st2.release_nodes().unwrap();
    assert!(released.capacity() >= 64);
    assert_eq!(st2.length(), 0);

    // an allocator with too-small capacity falls back to a fresh allocation
    let small: Vec<Node> = Vec::with_capacity(1);
    let st3 =
        Subtree::from_reader_with_allocator(&serialized[..], Some(move |_n: usize| small))
            .unwrap();
    assert_eq!(st3.length(), 4);
    assert_eq!(st3.root_hash(), st.root_hash());
}

// Truncated input fails with an error (Go: recovered panic / read error)
#[test]
fn deserialize_truncated_input_errors() {
    let st = get_subtree();
    let serialized = st.serialize().unwrap();

    for cut in [0, 10, 32, 55, 56, 100, serialized.len() - 1] {
        assert!(
            Subtree::from_bytes(&serialized[..cut]).is_err(),
            "cut at {cut} should fail"
        );
    }
}

#[cfg(feature = "serde")]
#[test]
fn node_json_uses_go_field_names() {
    let node = Node {
        hash: h("97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115"),
        fee: 12,
        size_in_bytes: 34,
    };

    let json = serde_json::to_string(&node).unwrap();

    assert_eq!(
        json,
        r#"{"txid":"97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115","fee":12,"size":34}"#
    );
}
