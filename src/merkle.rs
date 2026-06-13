//! Merkle tree construction, the port of go-subtree's merkle_tree.go.
//!
//! The store layout matches the Go implementation exactly: for N leaves the
//! store holds `next_power_of_two(N) - 1` interior hashes (the leaves
//! themselves are not stored), level by level from the bottom up, with the
//! root in the final slot. Phantom leaves beyond N are represented by the
//! all-zero hash; an odd-width node is lifted by hashing it with itself
//! (Bitcoin's duplicate-last-when-odd rule).

use crate::errors::{Error, Result};
use crate::hash::Hash;
use crate::power_of_two::{ceil_log2, next_power_of_two};
use crate::subtree::Node;

/// The chunk size above which a level is computed in parallel; matches
/// go-subtree's `routineSplitSize`.
const ROUTINE_SPLIT_SIZE: usize = 1024;

/// Builds a merkle tree store from the given nodes, the equivalent of
/// `BuildMerkleTreeStoreFromBytes`.
///
/// Returns an empty store for no nodes, and a single-element store holding
/// the leaf hash itself for one node (the Bitcoin rule that a lone
/// transaction is its own merkle root).
pub fn build_merkle_tree_store_from_bytes(nodes: &[Node]) -> Result<Vec<Hash>> {
    if nodes.is_empty() {
        return Ok(Vec::new());
    }

    let length = nodes.len();
    let next_pot = next_power_of_two(length);
    let array_size = next_pot * 2 - 1;

    if array_size == 1 {
        return Ok(vec![nodes[0].hash]);
    }

    let mut merkles = vec![Hash::ZERO; next_pot - 1];
    let height = ceil_log2(length);

    let mut merkle_from = 0usize;

    for h in 0..=height {
        let level_width = 1usize << (height - h);
        let merkle_to = merkle_from + level_width - 1;

        if merkle_to > merkle_from {
            calc_level(nodes, merkle_from, merkle_to, next_pot, &mut merkles);
        }

        merkle_from = merkle_to + 1;
    }

    Ok(merkles)
}

/// Computes one level of the tree. Pairs are read either from the leaf nodes
/// (when the virtual index is below next_pot) or from the already-computed
/// portion of the store, and written to `merkles[merkle_from/2 ..]`.
fn calc_level(
    nodes: &[Node],
    merkle_from: usize,
    merkle_to: usize,
    next_pot: usize,
    merkles: &mut [Hash],
) {
    let out_start = merkle_from / 2;
    let pairs = (merkle_to - merkle_from).div_ceil(2);

    let (read, write) = merkles.split_at_mut(out_start);
    let read: &[Hash] = read;
    let write = &mut write[..pairs];

    #[cfg(feature = "parallel")]
    {
        if merkle_to - merkle_from > ROUTINE_SPLIT_SIZE {
            use rayon::prelude::*;

            write.par_iter_mut().enumerate().for_each(|(j, out)| {
                *out = compute_pair(nodes, read, merkle_from, next_pot, j);
            });

            return;
        }
    }

    for (j, out) in write.iter_mut().enumerate() {
        *out = compute_pair(nodes, read, merkle_from, next_pot, j);
    }
}

/// Computes the parent hash for pair `j` of a level. The pair is read from
/// the leaves when its virtual index is below next_pot, otherwise from the
/// previously computed prefix of the store.
fn compute_pair(
    nodes: &[Node],
    read: &[Hash],
    merkle_from: usize,
    next_pot: usize,
    j: usize,
) -> Hash {
    let i = merkle_from + 2 * j;

    let (left, right) = if i < next_pot {
        (node_hash_at(nodes, i), node_hash_at(nodes, i + 1))
    } else {
        (read[i - next_pot], read[i - next_pot + 1])
    };

    calc_merkle(left, right)
}

/// Returns the hash at the given leaf index, or the zero hash if out of
/// bounds, the equivalent of `getNodeHashAt`.
fn node_hash_at(nodes: &[Node], index: usize) -> Hash {
    if index >= nodes.len() {
        return Hash::ZERO;
    }

    nodes[index].hash
}

/// Calculates the parent hash from the left and right child hashes, the
/// equivalent of `calcMerkle`:
/// - no left child (zero hash): the parent is the zero hash too
/// - no right child: the parent is the double SHA256 of the left child
///   concatenated with itself
/// - otherwise: the double SHA256 of left || right
pub(crate) fn calc_merkle(left: Hash, right: Hash) -> Hash {
    if left == Hash::ZERO {
        return Hash::ZERO;
    }

    let mut buf = [0u8; 64];
    buf[..32].copy_from_slice(&left.0);

    if right == Hash::ZERO {
        buf[32..].copy_from_slice(&left.0);
    } else {
        buf[32..].copy_from_slice(&right.0);
    }

    Hash::double_sha256(&buf)
}

/// Returns a merkle proof for the coinbase transaction across a chain of
/// subtrees, the equivalent of `GetMerkleProofForCoinbase`.
pub fn get_merkle_proof_for_coinbase<S: std::borrow::Borrow<crate::subtree::Subtree>>(
    subtrees: &[S],
) -> Result<Vec<Hash>> {
    use crate::power_of_two::ceil_power_of_two;
    use crate::subtree::Subtree;

    if subtrees.is_empty() {
        return Err(Error::NoSubtreesAvailable);
    }

    let mut merkle_proof = subtrees[0].borrow().get_merkle_proof(0)?;

    // Create a new tree with the root hashes of the subtrees
    let mut top_tree = Subtree::new_tree_by_leaf_count(ceil_power_of_two(subtrees.len()))?;

    for subtree in subtrees {
        let subtree = subtree.borrow();
        let root = subtree.root_hash().ok_or(Error::SubtreeNodesEmpty)?;

        top_tree.add_node(root, subtree.fees, subtree.size_in_bytes)?;
    }

    let top_merkle_proof = top_tree.get_merkle_proof(0)?;

    merkle_proof.extend(top_merkle_proof);

    Ok(merkle_proof)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subtree::Subtree;

    fn h(s: &str) -> Hash {
        Hash::from_hex(s).unwrap()
    }

    // Ported from merkle_tree_test.go TestGetMerkleProofForCoinbase
    #[test]
    fn merkle_proof_for_coinbase() {
        let hash1 = h("97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115");
        let hash2 = h("7ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d");
        let hash3 = h("3070fb937289e24720c827cbc24f3fce5c361cd7e174392a700a9f42051609e0");
        let hash4 = h("d3cde0ab7142cc99acb31c5b5e1e941faed1c5cf5f8b63ed663972845d663487");

        let hash5 = h("87af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115");
        let hash6 = h("6ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d");
        let hash7 = h("2070fb937289e24720c827cbc24f3fce5c361cd7e174392a700a9f42051609e0");
        let hash8 = h("c3cde0ab7142cc99acb31c5b5e1e941faed1c5cf5f8b63ed663972845d663487");

        let mut subtree1 = Subtree::new_tree(2).unwrap();
        subtree1.add_node(hash1, 12, 0).unwrap();
        subtree1.add_node(hash2, 13, 0).unwrap();
        subtree1.add_node(hash3, 14, 0).unwrap();
        subtree1.add_node(hash4, 15, 0).unwrap();

        let mut subtree2 = Subtree::new_tree(2).unwrap();
        subtree2.add_node(hash5, 16, 0).unwrap();
        subtree2.add_node(hash6, 17, 0).unwrap();
        subtree2.add_node(hash7, 18, 0).unwrap();
        subtree2.add_node(hash8, 19, 0).unwrap();

        let merkle_proof =
            get_merkle_proof_for_coinbase(&[&subtree1, &subtree2]).unwrap();

        assert_eq!(
            merkle_proof[0].to_string(),
            "7ce05dda56bc523048186c0f0474eb21c92fe35de6d014bd016834637a3ed08d"
        );
        assert_eq!(
            merkle_proof[1].to_string(),
            "c32db78e5f8437648888713982ea3d49628dbde0b4b48857147f793b55d26f09"
        );

        let mut top_tree = Subtree::new_tree_by_leaf_count(2).unwrap();
        top_tree
            .add_node(subtree1.root_hash().unwrap(), subtree1.fees, subtree1.size_in_bytes)
            .unwrap();
        top_tree
            .add_node(subtree2.root_hash().unwrap(), subtree2.fees, subtree1.size_in_bytes)
            .unwrap();

        assert_eq!(
            top_tree.root_hash().unwrap().to_string(),
            "86867b9f3e7dcb4bdf5b5cc99322122fe492bc466621f3709d4e389e7e14c16c"
        );
    }

    #[test]
    fn merkle_proof_for_coinbase_empty_subtrees() {
        let err = get_merkle_proof_for_coinbase::<&Subtree>(&[]).unwrap_err();

        assert!(matches!(err, Error::NoSubtreesAvailable));
    }

    #[test]
    fn merkle_proof_for_coinbase_empty_subtree_errors() {
        let subtree = Subtree::new_tree(2).unwrap();

        assert!(get_merkle_proof_for_coinbase(&[&subtree]).is_err());
    }

    // Ported from merkle_tree_test.go TestBuildMerkleTreeStoreFromBytesExtended
    #[test]
    fn build_empty_nodes() {
        let merkles = build_merkle_tree_store_from_bytes(&[]).unwrap();

        assert!(merkles.is_empty());
    }

    #[test]
    fn build_single_node() {
        let hash1 = h("97af9ad3583e2f83fc1e44e475e3a3ee31ec032449cc88b491479ef7d187c115");
        let nodes = vec![Node {
            hash: hash1,
            fee: 1,
            size_in_bytes: 1,
        }];

        let merkles = build_merkle_tree_store_from_bytes(&nodes).unwrap();

        assert_eq!(merkles.len(), 1);
        assert_eq!(merkles[0], hash1);
    }

    #[test]
    fn build_odd_number_of_nodes() {
        // Three leaves: the right branch lifts leaf 3 by self-hashing.
        let n = |b: u8| Node {
            hash: Hash([b; 32]),
            fee: 0,
            size_in_bytes: 0,
        };

        let nodes = vec![n(1), n(2), n(3)];
        let merkles = build_merkle_tree_store_from_bytes(&nodes).unwrap();

        // next_pot = 4 → store size 3
        assert_eq!(merkles.len(), 3);

        let h01 = calc_merkle(Hash([1; 32]), Hash([2; 32]));
        let h22 = calc_merkle(Hash([3; 32]), Hash::ZERO); // self-hash
        let root = calc_merkle(h01, h22);

        assert_eq!(merkles[0], h01);
        assert_eq!(merkles[1], h22);
        assert_eq!(merkles[2], root);
    }

    #[test]
    fn build_large_tree_parallel_matches_sequential_rules() {
        // Exercise the parallel path (> 1024 pairs at the leaf level) and
        // confirm the root equals a straightforward reference computation.
        let count = 3000usize;
        let nodes: Vec<Node> = (0..count)
            .map(|i| {
                let mut b = [0u8; 32];
                b[..8].copy_from_slice(&(i as u64).to_le_bytes());

                Node {
                    hash: Hash(b),
                    fee: 0,
                    size_in_bytes: 0,
                }
            })
            .collect();

        let merkles = build_merkle_tree_store_from_bytes(&nodes).unwrap();
        let root = merkles[merkles.len() - 1];

        // Reference: simple level-by-level fold with the same rules.
        let mut level: Vec<Hash> = nodes.iter().map(|n| n.hash).collect();
        while level.len() > 1 {
            let mut next = Vec::with_capacity(level.len().div_ceil(2));

            for pair in level.chunks(2) {
                let left = pair[0];
                let right = if pair.len() == 2 { pair[1] } else { Hash::ZERO };
                next.push(calc_merkle(left, right));
            }

            level = next;
        }

        assert_eq!(root, level[0]);
    }
}
