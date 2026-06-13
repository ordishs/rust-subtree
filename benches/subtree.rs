//! Port of go-subtree's benchmarks: the five live benchmarks in
//! subtree_benchmark_test.go / mmap_benchmark_test.go plus the
//! deserialize / NewTxInpoints / NodeIndex benchmarks from the README's
//! results table.
//!
//! The deserialize benches use 2^20 leaves, the same scale as the Go
//! README numbers (48 MB of node data per op), so the results are
//! directly comparable.

use std::hint::black_box;
use std::time::Duration;

use criterion::{criterion_group, criterion_main, BatchSize, Criterion, Throughput};
use subtree::{deserialize_nodes_from_reader, Hash, Subtree, Tx, TxInpoints};

const BASE_TX_HEX: &str = "010000000000000000ef0158ef6d539bf88c850103fa127a92775af48dba580c36bbde4dc6d8b9da83256d050000006a47304402200ca69c5672d0e0471cd4ff1f9993f16103fc29b98f71e1a9760c828b22cae61c0220705e14aa6f3149130c3a6aa8387c51e4c80c6ae52297b2dabfd68423d717be4541210286dbe9cd647f83a4a6b29d2a2d3227a897a4904dc31769502cb013cbe5044dddffffffff8c2f6002000000001976a914308254c746057d189221c36418ba93337de33bc988ac03002d3101000000001976a91498cde576de501ceb5bb1962c6e49a4d1af17730788ac80969800000000001976a914eb7772212c334c0bdccee75c0369aa675fc21d2088ac706b9600000000001976a914a32f7eaae3afd5f73a2d6009b93f91aa11d16eef88ac00000000";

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

fn gen_hashes(n: usize) -> Vec<Hash> {
    let mut rng = XorShift64(0x1234_5678_9abc_def1);

    (0..n)
        .map(|_| {
            let mut b = [0u8; 32];
            for chunk in b.chunks_mut(8) {
                chunk.copy_from_slice(&rng.next().to_le_bytes());
            }
            b[0] = 0; // never the coinbase placeholder

            Hash(b)
        })
        .collect()
}

/// Builds the 2^20-leaf subtree used by the serialize/deserialize benches.
fn build_big_subtree() -> Subtree {
    let hashes = gen_hashes(1 << 20);

    let mut st = Subtree::new_incomplete_tree_by_leaf_count(1 << 20).unwrap();
    for h in &hashes {
        st.add_node(*h, 111, 234).unwrap();
    }

    // cache the root, as a steady-state subtree would have
    let _ = st.root_hash();

    st
}

// BenchmarkSubtreeAddNode / BenchmarkSubtreeAddNode_Heap / _Mmap
fn bench_add_node(c: &mut Criterion) {
    const N: usize = 65_536;
    let hashes = gen_hashes(N);

    let mut g = c.benchmark_group("add_node");
    g.throughput(Throughput::Elements(N as u64));
    g.warm_up_time(Duration::from_millis(500));
    g.measurement_time(Duration::from_secs(3));

    g.bench_function("heap_64k", |b| {
        b.iter_batched(
            || Subtree::new_tree_by_leaf_count(N).unwrap(),
            |mut st| {
                for h in &hashes {
                    st.add_node(*h, 111, 0).unwrap();
                }

                st
            },
            BatchSize::LargeInput,
        )
    });

    #[cfg(feature = "mmap")]
    g.bench_function("mmap_64k", |b| {
        let dir = std::env::temp_dir();

        b.iter_batched(
            || Subtree::new_tree_by_leaf_count_mmap(N, &dir).unwrap(),
            |mut st| {
                for h in &hashes {
                    st.add_node(*h, 111, 0).unwrap();
                }

                st
            },
            BatchSize::LargeInput,
        )
    });

    g.finish();
}

// BenchmarkSubtreeSerialize / BenchmarkSubtreeSerializeNodes
fn bench_serialize(c: &mut Criterion) {
    let st = build_big_subtree();

    let mut g = c.benchmark_group("serialize");
    g.throughput(Throughput::Bytes((st.length() * 48) as u64));
    g.sample_size(20);
    g.warm_up_time(Duration::from_millis(500));
    g.measurement_time(Duration::from_secs(5));

    g.bench_function("serialize_1m", |b| {
        b.iter(|| black_box(st.serialize().unwrap()))
    });

    g.bench_function("serialize_nodes_1m", |b| {
        b.iter(|| black_box(st.serialize_nodes().unwrap()))
    });

    g.finish();
}

// Subtree_Deserialize / Subtree_DeserializeFromReader /
// Subtree_DeserializeNodesFromReader (README table, 2^20 leaves)
fn bench_deserialize(c: &mut Criterion) {
    let st = build_big_subtree();
    let bytes = st.serialize().unwrap();

    let mut g = c.benchmark_group("deserialize");
    g.throughput(Throughput::Bytes(bytes.len() as u64));
    g.sample_size(10);
    g.warm_up_time(Duration::from_millis(500));
    g.measurement_time(Duration::from_secs(5));

    g.bench_function("from_bytes_1m", |b| {
        b.iter(|| black_box(Subtree::from_bytes(black_box(&bytes)).unwrap()))
    });

    g.bench_function("nodes_from_reader_1m", |b| {
        b.iter(|| black_box(deserialize_nodes_from_reader(black_box(&bytes[..])).unwrap()))
    });

    #[cfg(feature = "mmap")]
    g.bench_function("from_reader_mmap_1m", |b| {
        let dir = std::env::temp_dir();

        b.iter(|| black_box(Subtree::from_reader_mmap(black_box(&bytes[..]), &dir).unwrap()))
    });

    g.finish();
}

// NewTxInpoints (README table)
fn bench_tx_inpoints(c: &mut Criterion) {
    let tx = Tx::from_bytes(&hex::decode(BASE_TX_HEX).unwrap()).unwrap();

    c.bench_function("new_tx_inpoints_from_tx", |b| {
        b.iter(|| black_box(TxInpoints::from_tx(black_box(&tx)).unwrap()))
    });
}

// SubtreeNodeIndex (README table)
fn bench_node_index(c: &mut Criterion) {
    let st = build_big_subtree();
    let hashes: Vec<Hash> = st.nodes().iter().map(|n| n.hash).collect();

    // first lookup builds the index; do it outside the timing loop
    assert_eq!(st.node_index(&hashes[0]), Some(0));

    c.bench_function("node_index_1m", |b| {
        let mut i = 0usize;

        b.iter(|| {
            i = (i + 1) & ((1 << 20) - 1);

            black_box(st.node_index(black_box(&hashes[i])))
        })
    });
}

criterion_group!(
    benches,
    bench_add_node,
    bench_serialize,
    bench_deserialize,
    bench_tx_inpoints,
    bench_node_index
);
criterion_main!(benches);
