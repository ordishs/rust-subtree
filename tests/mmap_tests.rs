//! Port of go-subtree's mmap_test.go.

#![cfg(feature = "mmap")]

use subtree::{Hash, Subtree};

fn hash_n(n: u64) -> Hash {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&n.to_le_bytes());

    Hash(b)
}

fn tmp_dir() -> std::path::PathBuf {
    std::env::temp_dir()
}

// TestMmapSubtree_AddNodesAndRootHash
#[test]
fn mmap_add_nodes_and_root_hash() {
    let dir = tmp_dir();

    let mut mmap_st = Subtree::new_tree_mmap(4, &dir).unwrap();
    let mut heap_st = Subtree::new_tree(4).unwrap();

    assert!(mmap_st.is_mmap_backed());
    assert!(!heap_st.is_mmap_backed());

    for i in 0..16u64 {
        mmap_st.add_node(hash_n(i + 1), i + 100, i + 200).unwrap();
        heap_st.add_node(hash_n(i + 1), i + 100, i + 200).unwrap();
    }

    assert!(mmap_st.is_complete());
    assert_eq!(mmap_st.fees, heap_st.fees);
    assert_eq!(mmap_st.size_in_bytes, heap_st.size_in_bytes);

    // identical root hash regardless of backing
    assert_eq!(mmap_st.root_hash(), heap_st.root_hash());

    mmap_st.close();
    assert!(!mmap_st.is_mmap_backed());
}

// TestMmapSubtree_RemoveNode
#[test]
fn mmap_remove_node() {
    let dir = tmp_dir();
    let mut st = Subtree::new_tree_mmap(2, &dir).unwrap();

    for i in 0..4u64 {
        st.add_node(hash_n(i + 1), 10, 20).unwrap();
    }

    st.remove_node_at_index(1).unwrap();

    assert_eq!(st.length(), 3);
    assert_eq!(st.nodes()[0].hash, hash_n(1));
    assert_eq!(st.nodes()[1].hash, hash_n(3));
    assert_eq!(st.nodes()[2].hash, hash_n(4));
    assert_eq!(st.fees, 30);
}

// TestMmapSubtree_Duplicate
#[test]
fn mmap_duplicate_is_heap_backed() {
    let dir = tmp_dir();
    let mut st = Subtree::new_tree_mmap(2, &dir).unwrap();

    for i in 0..4u64 {
        st.add_node(hash_n(i + 1), 10, 20).unwrap();
    }

    let dup = st.duplicate();

    assert!(!dup.is_mmap_backed());
    assert_eq!(dup.nodes(), st.nodes());
    assert_eq!(dup.root_hash(), st.root_hash());
}

// TestMmapSubtree_Serialize
#[test]
fn mmap_serialize_matches_heap() {
    let dir = tmp_dir();

    let mut mmap_st = Subtree::new_tree_mmap(3, &dir).unwrap();
    let mut heap_st = Subtree::new_tree(3).unwrap();

    for i in 0..8u64 {
        mmap_st.add_node(hash_n(i + 1), i, i * 2).unwrap();
        heap_st.add_node(hash_n(i + 1), i, i * 2).unwrap();
    }

    let mmap_bytes = mmap_st.serialize().unwrap();
    let heap_bytes = heap_st.serialize().unwrap();

    assert_eq!(mmap_bytes, heap_bytes);
}

// TestMmapSubtree_ByLeafCount
#[test]
fn mmap_by_leaf_count() {
    let dir = tmp_dir();

    let st = Subtree::new_tree_by_leaf_count_mmap(16, &dir).unwrap();
    assert_eq!(st.size(), 16);
    assert!(st.is_mmap_backed());

    assert!(Subtree::new_tree_by_leaf_count_mmap(15, &dir).is_err());
}

// TestMmapSubtree_NodeIndex
#[test]
fn mmap_node_index() {
    let dir = tmp_dir();
    let mut st = Subtree::new_tree_mmap(2, &dir).unwrap();

    for i in 0..4u64 {
        st.add_node(hash_n(i + 1), 0, 0).unwrap();
    }

    assert_eq!(st.node_index(&hash_n(3)), Some(2));
    assert_eq!(st.node_index(&hash_n(99)), None);
    assert!(st.has_node(&hash_n(1)));
}

// TestMmapSubtree_DeserializeFromReaderMmap
#[test]
fn mmap_deserialize_from_reader() {
    let dir = tmp_dir();

    let mut heap_st = Subtree::new_tree(3).unwrap();
    for i in 0..8u64 {
        heap_st.add_node(hash_n(i + 1), i, i * 2).unwrap();
    }
    heap_st
        .add_conflicting_node(hash_n(2))
        .unwrap();

    let serialized = heap_st.serialize().unwrap();

    let mmap_st = Subtree::from_reader_mmap(&serialized[..], &dir).unwrap();

    assert!(mmap_st.is_mmap_backed());
    assert_eq!(mmap_st.length(), 8);
    assert_eq!(mmap_st.fees, heap_st.fees);
    assert_eq!(mmap_st.root_hash(), heap_st.root_hash());
    assert_eq!(mmap_st.nodes(), heap_st.nodes());
    assert_eq!(mmap_st.conflicting_nodes, heap_st.conflicting_nodes);

    // and it serializes back to the identical bytes
    assert_eq!(mmap_st.serialize().unwrap(), serialized);
}

// TestMmapSubtree_HeapCloseIsNoop
#[test]
fn heap_close_is_noop() {
    let mut st = Subtree::new_tree(2).unwrap();
    st.add_node(hash_n(1), 0, 0).unwrap();

    st.close();
    st.close(); // safe to call multiple times

    assert_eq!(st.length(), 1);
}

// TestMmapSubtree_LargeCapacity
#[test]
fn mmap_large_capacity() {
    let dir = tmp_dir();

    // 2^17 = 131072 nodes = 6 MB backing file
    let mut st = Subtree::new_tree_mmap(17, &dir).unwrap();

    for i in 0..1000u64 {
        st.add_node(hash_n(i + 1), 1, 1).unwrap();
    }

    assert_eq!(st.length(), 1000);
    assert_eq!(st.size(), 131_072);
    assert!(st.root_hash().is_some());
}
