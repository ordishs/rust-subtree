//! Port of go-subtree's subtree_fuzz_test.go as deterministic property
//! sweeps (the same invariants, driven by a seeded xorshift generator plus
//! the Go seed corpus values).

use subtree::{
    ceil_power_of_two, is_power_of_two, next_lower_power_of_two, next_power_of_two, Hash, Subtree,
};

struct XorShift64(u64);

impl XorShift64 {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;

        x
    }
}

fn corpus_and_random(seed: u64, count: usize, max: u64) -> Vec<usize> {
    let mut values: Vec<usize> = vec![0, 1, 2, 7, 8, 15, 16, 31, 32, 1024, 1073741823];
    let mut rng = XorShift64(seed);

    for _ in 0..count {
        values.push((rng.next() % max) as usize);
    }

    values
}

// FuzzCeilPowerOfTwo
#[test]
fn ceil_power_of_two_properties() {
    for num in corpus_and_random(0x1234_5678, 5000, 1 << 40) {
        let result = ceil_power_of_two(num);

        // Property 1: result >= 1
        assert!(result >= 1, "ceil_power_of_two({num}) = {result}, want >= 1");

        // Property 2: result is a power of 2
        assert!(
            is_power_of_two(result),
            "ceil_power_of_two({num}) = {result}, not a power of 2"
        );

        // Property 3: for positive input, result >= input
        if num > 0 {
            assert!(result >= num, "ceil_power_of_two({num}) = {result}");
        }

        // Property 4: minimality
        if num > 1 && !is_power_of_two(num) {
            assert!(
                result / 2 < num,
                "ceil_power_of_two({num}) = {result} is not minimal"
            );
        }
    }
}

// FuzzNextPowerOfTwo
#[test]
fn next_power_of_two_properties() {
    for n in corpus_and_random(0x9abc_def0, 5000, 1 << 40) {
        if n == 0 {
            continue; // Go skips non-positive input
        }

        let result = next_power_of_two(n);

        assert!(
            is_power_of_two(result),
            "next_power_of_two({n}) = {result}, not a power of 2"
        );
        assert!(result >= n, "next_power_of_two({n}) = {result}, want >= {n}");

        if is_power_of_two(n) {
            assert_eq!(result, n);
        } else {
            assert!(result / 2 < n, "next_power_of_two({n}) = {result} not minimal");
        }
    }
}

// FuzzNextLowerPowerOfTwo
#[test]
fn next_lower_power_of_two_properties() {
    for x in corpus_and_random(0x5555_aaaa, 5000, 1 << 40) {
        let result = next_lower_power_of_two(x);

        if x == 0 {
            assert_eq!(result, 0);
            continue;
        }

        assert!(
            is_power_of_two(result),
            "next_lower_power_of_two({x}) = {result}, not a power of 2"
        );
        assert!(result <= x);

        if x > 1 && !is_power_of_two(x) {
            assert!(result * 2 > x, "next_lower_power_of_two({x}) = {result} not maximal");
        }

        if is_power_of_two(x) {
            assert_eq!(result, x);
        }
    }
}

// Serialization round-trip property across many random shapes: any subtree
// built from random nodes (and random conflicting subsets) must round-trip
// byte-identically through serialize/from_bytes.
#[test]
fn serialize_round_trip_property() {
    let mut rng = XorShift64(0xdead_beef);

    for height in 0..7usize {
        let capacity = 1usize << height;

        // try a few random fill levels per height
        for _ in 0..5 {
            let fill = 1 + (rng.next() as usize) % capacity;

            let mut st = Subtree::new_tree(height).unwrap();
            let mut hashes = Vec::with_capacity(fill);

            for _ in 0..fill {
                let mut b = [0u8; 32];
                for chunk in b.chunks_mut(8) {
                    chunk.copy_from_slice(&rng.next().to_le_bytes());
                }
                // avoid the (all-0xFF) coinbase placeholder
                b[0] = 0;

                let hash = Hash(b);
                hashes.push(hash);
                st.add_node(hash, rng.next() % 100_000, rng.next() % 1_000_000)
                    .unwrap();
            }

            // random conflicting subset
            for hash in &hashes {
                if rng.next() % 4 == 0 {
                    st.add_conflicting_node(*hash).unwrap();
                }
            }

            let serialized = st.serialize().unwrap();
            let restored = Subtree::from_bytes(&serialized).unwrap();

            assert_eq!(restored.fees, st.fees);
            assert_eq!(restored.size_in_bytes, st.size_in_bytes);
            assert_eq!(restored.nodes(), st.nodes());
            assert_eq!(restored.conflicting_nodes, st.conflicting_nodes);
            assert_eq!(restored.root_hash(), st.root_hash());
            assert_eq!(restored.serialize().unwrap(), serialized);
        }
    }
}

// Merkle proof property: every leaf's proof must reconstruct the root.
#[test]
fn merkle_proof_reconstructs_root_property() {
    let mut rng = XorShift64(0x0bad_cafe);

    for leaf_count in [1usize, 2, 3, 4, 5, 6, 7, 8, 13, 16, 21, 32] {
        let mut st = Subtree::new_incomplete_tree_by_leaf_count(leaf_count).unwrap();

        for _ in 0..leaf_count {
            let mut b = [0u8; 32];
            for chunk in b.chunks_mut(8) {
                chunk.copy_from_slice(&rng.next().to_le_bytes());
            }
            b[0] = 0;

            st.add_node(Hash(b), 1, 1).unwrap();
        }

        let root = st.root_hash().unwrap();

        for index in 0..leaf_count {
            let proof = st.get_merkle_proof(index).unwrap();

            // fold the proof back up to the root
            let mut current = st.nodes()[index].hash;
            let mut pos = index;

            for sibling in &proof {
                let mut buf = [0u8; 64];

                if pos % 2 == 0 {
                    buf[..32].copy_from_slice(current.as_ref());
                    buf[32..].copy_from_slice(sibling.as_ref());
                } else {
                    buf[..32].copy_from_slice(sibling.as_ref());
                    buf[32..].copy_from_slice(current.as_ref());
                }

                current = Hash::double_sha256(&buf);
                pos /= 2;
            }

            assert_eq!(
                current, root,
                "proof for leaf {index} of {leaf_count} must reconstruct the root"
            );
        }
    }
}
