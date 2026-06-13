//! The core Subtree type, the port of go-subtree's subtree.go.
//!
//! API mapping notes versus Go:
//! - Mutating methods take `&mut self`, which gives the compile-time
//!   exclusivity that Go's partial `sync.RWMutex` usage approximates.
//!   `add_subtree_node` / `add_node` therefore cover both the locked and
//!   "WithoutLock" Go variants.
//! - `root_hash()` returns `Option<Hash>` instead of a nil-able pointer.
//! - Deserialization returns errors instead of recovered panics.
//! - mmap-backed subtrees release their mapping and backing file on Drop;
//!   `close()` exists for eager release, matching Go's `Close()`.

use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::sync::RwLock;

use crate::errors::{Error, Result};
use crate::hash::{Hash, HASH_SIZE};
use crate::merkle::build_merkle_tree_store_from_bytes;
use crate::power_of_two::{bits_len, ceil_log2, is_power_of_two};
use crate::storage::NodeStorage;
use crate::tx::read_full;
use crate::txmap::{TxHashMap, TxMap};
use crate::coinbase_placeholder::COINBASE_PLACEHOLDER_HASH;

/// The size of the read buffer used by the streaming deserializers,
/// matching go-subtree's 32KB bufio buffers.
const READ_BUF_SIZE: usize = 32 * 1024;

/// Cap on speculative pre-allocation when deserializing untrusted input.
/// Valid data is unaffected (vectors grow to the true size); malformed
/// length prefixes fail with a read error instead of attempting a huge
/// up-front allocation (which Go "handles" via a recovered panic).
const MAX_PREALLOC_NODES: usize = 1 << 20;

/// A node in the subtree, the equivalent of go-subtree's `Node`.
///
/// `#[repr(C)]` with no padding (32 + 8 + 8 = 48 bytes), which makes it safe
/// to store in mmap'd memory.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Node {
    /// Named "txid" in JSON so that UIs know to link to /tx/<txid>,
    /// matching the Go struct tag.
    #[cfg_attr(feature = "serde", serde(rename = "txid"))]
    pub hash: Hash,
    pub fee: u64,
    #[cfg_attr(feature = "serde", serde(rename = "size"))]
    pub size_in_bytes: u64,
}

/// A subtree in a merkle tree structure, the equivalent of go-subtree's
/// `Subtree`.
pub struct Subtree {
    pub height: usize,
    pub fees: u64,
    pub size_in_bytes: u64,
    pub fee_hash: Hash,
    pub conflicting_nodes: Vec<Hash>,

    pub(crate) nodes: NodeStorage,

    // temporary (calculated) state
    root_hash: RwLock<Option<Hash>>,
    tree_size: usize,
    /// What Go's cap(Nodes) would be; reported by `size()`.
    capacity: usize,
    node_index: RwLock<Option<HashMap<Hash, usize>>>,
}

impl Subtree {
    // ------------------------------------------------------------------
    // Constructors
    // ------------------------------------------------------------------

    /// Creates a new Subtree with a fixed height (the number of levels in
    /// the merkle tree), the equivalent of `NewTree`.
    pub fn new_tree(height: usize) -> Result<Subtree> {
        let tree_size = 1usize
            .checked_shl(height as u32)
            .filter(|_| height < usize::BITS as usize)
            .ok_or(Error::Conversion)?;

        Ok(Subtree {
            nodes: NodeStorage::Heap(Vec::with_capacity(tree_size)),
            height,
            fees: 0,
            size_in_bytes: 0,
            fee_hash: Hash::ZERO,
            conflicting_nodes: Vec::new(),
            root_hash: RwLock::new(None),
            tree_size,
            capacity: tree_size,
            node_index: RwLock::new(None),
        })
    }

    /// Creates a new Subtree with a height calculated from the maximum
    /// number of leaves, which must be a power of two. The equivalent of
    /// `NewTreeByLeafCount`.
    pub fn new_tree_by_leaf_count(max_number_of_leaves: usize) -> Result<Subtree> {
        if !is_power_of_two(max_number_of_leaves) {
            return Err(Error::NotPowerOfTwo);
        }

        Subtree::new_tree(ceil_log2(max_number_of_leaves) as usize)
    }

    /// Creates a new Subtree with a height calculated from the maximum
    /// number of leaves (not required to be a power of two), the equivalent
    /// of `NewIncompleteTreeByLeafCount`.
    pub fn new_incomplete_tree_by_leaf_count(max_number_of_leaves: usize) -> Result<Subtree> {
        if max_number_of_leaves == 0 {
            // Go computes a negative height from log2(0) and NewTree then
            // rejects it; surface the same error.
            return Err(Error::HeightNegative);
        }

        Subtree::new_tree(ceil_log2(max_number_of_leaves) as usize)
    }

    /// Creates a new Subtree with a fixed height, using a file-backed mmap
    /// for the node array. The backing file is created in `dir` and removed
    /// when the subtree is dropped (or `close()`d). The equivalent of
    /// `NewTreeMmap`.
    #[cfg(feature = "mmap")]
    pub fn new_tree_mmap(height: usize, dir: &std::path::Path) -> Result<Subtree> {
        let tree_size = 1usize
            .checked_shl(height as u32)
            .filter(|_| height < usize::BITS as usize)
            .ok_or(Error::Conversion)?;

        let storage = crate::storage::MmapNodes::new(tree_size, dir)?;

        Ok(Subtree {
            nodes: NodeStorage::Mmap(storage),
            height,
            fees: 0,
            size_in_bytes: 0,
            fee_hash: Hash::ZERO,
            conflicting_nodes: Vec::new(),
            root_hash: RwLock::new(None),
            tree_size,
            capacity: tree_size,
            node_index: RwLock::new(None),
        })
    }

    /// Creates a new mmap-backed Subtree with a height calculated from the
    /// maximum number of leaves, the equivalent of `NewTreeByLeafCountMmap`.
    #[cfg(feature = "mmap")]
    pub fn new_tree_by_leaf_count_mmap(
        max_number_of_leaves: usize,
        dir: &std::path::Path,
    ) -> Result<Subtree> {
        if !is_power_of_two(max_number_of_leaves) {
            return Err(Error::NotPowerOfTwo);
        }

        Subtree::new_tree_mmap(ceil_log2(max_number_of_leaves) as usize, dir)
    }

    /// Creates a new Subtree from the provided byte slice, the equivalent of
    /// `NewSubtreeFromBytes`.
    pub fn from_bytes(b: &[u8]) -> Result<Subtree> {
        Subtree::from_reader(b)
    }

    /// Creates a new Subtree from the provided reader, the equivalent of
    /// `NewSubtreeFromReader`.
    pub fn from_reader<R: Read>(reader: R) -> Result<Subtree> {
        Subtree::from_reader_with_allocator(reader, None::<fn(usize) -> Vec<Node>>)
    }

    /// Creates a new Subtree from the provided reader, obtaining the node
    /// backing storage from the caller-supplied allocator. The allocator
    /// receives the leaf count and should return a Vec with at least that
    /// capacity (its contents are cleared); a smaller-capacity Vec falls
    /// back to a fresh allocation. The equivalent of
    /// `DeserializeFromReaderWithAllocator`, enabling node-buffer pooling
    /// across subtrees.
    pub fn from_reader_with_allocator<R: Read, F: FnOnce(usize) -> Vec<Node>>(
        reader: R,
        alloc: Option<F>,
    ) -> Result<Subtree> {
        let mut buf = BufReader::with_capacity(READ_BUF_SIZE, reader);

        let mut hash = [0u8; HASH_SIZE];
        read_full(&mut buf, &mut hash, "root hash")?;
        let root_hash = Hash(hash);

        let mut bytes8 = [0u8; 8];

        read_full(&mut buf, &mut bytes8, "fees")?;
        let fees = u64::from_le_bytes(bytes8);

        read_full(&mut buf, &mut bytes8, "sizeInBytes")?;
        let size_in_bytes = u64::from_le_bytes(bytes8);

        read_full(&mut buf, &mut bytes8, "number of leaves")?;
        let num_leaves = u64::from_le_bytes(bytes8) as usize;

        let mut nodes = match alloc {
            Some(f) => {
                let mut v = f(num_leaves);
                v.clear();

                if v.capacity() >= num_leaves {
                    v
                } else {
                    Vec::with_capacity(num_leaves.min(MAX_PREALLOC_NODES))
                }
            }
            None => Vec::with_capacity(num_leaves.min(MAX_PREALLOC_NODES)),
        };

        let mut bytes48 = [0u8; 48];
        for _ in 0..num_leaves {
            read_full(&mut buf, &mut bytes48, "node")?;

            nodes.push(Node {
                hash: Hash::new(&bytes48[..32]).expect("32-byte slice"),
                fee: u64::from_le_bytes(bytes48[32..40].try_into().expect("8 bytes")),
                size_in_bytes: u64::from_le_bytes(bytes48[40..48].try_into().expect("8 bytes")),
            });
        }

        let conflicting_nodes = deserialize_conflicting_nodes(&mut buf)?;

        Ok(Subtree {
            nodes: NodeStorage::Heap(nodes),
            height: ceil_log2(num_leaves) as usize,
            fees,
            size_in_bytes,
            fee_hash: Hash::ZERO,
            conflicting_nodes,
            root_hash: RwLock::new(Some(root_hash)),
            tree_size: num_leaves,
            capacity: num_leaves,
            node_index: RwLock::new(None),
        })
    }

    /// Creates a new Subtree from the provided reader, with nodes backed by
    /// a file-backed mmap in the given directory. The equivalent of
    /// `NewSubtreeFromReaderMmap`.
    #[cfg(feature = "mmap")]
    pub fn from_reader_mmap<R: Read>(reader: R, dir: &std::path::Path) -> Result<Subtree> {
        let mut buf = BufReader::with_capacity(READ_BUF_SIZE, reader);

        let mut hash = [0u8; HASH_SIZE];
        read_full(&mut buf, &mut hash, "root hash")?;
        let root_hash = Hash(hash);

        let mut bytes8 = [0u8; 8];

        read_full(&mut buf, &mut bytes8, "fees")?;
        let fees = u64::from_le_bytes(bytes8);

        read_full(&mut buf, &mut bytes8, "sizeInBytes")?;
        let size_in_bytes = u64::from_le_bytes(bytes8);

        read_full(&mut buf, &mut bytes8, "number of leaves")?;
        let num_leaves = u64::from_le_bytes(bytes8) as usize;

        let mut storage = crate::storage::MmapNodes::new(num_leaves, dir)?;

        let mut bytes48 = [0u8; 48];
        for _ in 0..num_leaves {
            read_full(&mut buf, &mut bytes48, "node")?;

            storage.push(Node {
                hash: Hash::new(&bytes48[..32]).expect("32-byte slice"),
                fee: u64::from_le_bytes(bytes48[32..40].try_into().expect("8 bytes")),
                size_in_bytes: u64::from_le_bytes(bytes48[40..48].try_into().expect("8 bytes")),
            });
        }

        let conflicting_nodes = deserialize_conflicting_nodes(&mut buf)?;

        Ok(Subtree {
            nodes: NodeStorage::Mmap(storage),
            height: ceil_log2(num_leaves) as usize,
            fees,
            size_in_bytes,
            fee_hash: Hash::ZERO,
            conflicting_nodes,
            root_hash: RwLock::new(Some(root_hash)),
            tree_size: num_leaves,
            capacity: num_leaves,
            node_index: RwLock::new(None),
        })
    }

    // ------------------------------------------------------------------
    // Resource management
    // ------------------------------------------------------------------

    /// Releases resources associated with this subtree. For mmap-backed
    /// subtrees this unmaps the region and removes the backing file (the
    /// node data becomes empty). For heap-backed subtrees this is a no-op.
    /// Safe to call multiple times. The equivalent of `Close` — but unlike
    /// Go, Drop also performs this cleanup automatically.
    pub fn close(&mut self) {
        if self.nodes.is_mmap_backed() {
            self.nodes = NodeStorage::Heap(Vec::new());
        }
    }

    /// Returns true if this subtree's nodes are backed by mmap'd memory,
    /// the equivalent of `IsMmapBacked`.
    pub fn is_mmap_backed(&self) -> bool {
        self.nodes.is_mmap_backed()
    }

    /// Hands the node backing storage back to the caller (with its full
    /// capacity preserved, for pooling) and leaves the subtree with no
    /// nodes. Returns None for mmap-backed subtrees. The equivalent of
    /// `ReleaseNodes`.
    pub fn release_nodes(&mut self) -> Option<Vec<Node>> {
        match &mut self.nodes {
            NodeStorage::Heap(v) => {
                if v.capacity() == 0 && v.is_empty() {
                    return None;
                }

                Some(std::mem::take(v))
            }
            #[cfg(feature = "mmap")]
            NodeStorage::Mmap(_) => None,
        }
    }

    // ------------------------------------------------------------------
    // Accessors
    // ------------------------------------------------------------------

    /// The nodes currently in the subtree (Go exposes this as the public
    /// `Nodes` field).
    pub fn nodes(&self) -> &[Node] {
        self.nodes.as_slice()
    }

    /// Returns the capacity of the subtree, the equivalent of `Size`
    /// (Go's `cap(Nodes)`).
    pub fn size(&self) -> usize {
        self.capacity
    }

    /// Returns the number of nodes in the subtree, the equivalent of
    /// `Length`.
    pub fn length(&self) -> usize {
        self.nodes.len()
    }

    /// Checks if the subtree has reached its full capacity, the equivalent
    /// of `IsComplete`.
    pub fn is_complete(&self) -> bool {
        self.nodes.len() == self.capacity
    }

    // ------------------------------------------------------------------
    // Mutation
    // ------------------------------------------------------------------

    /// Replaces the root (first) node of the subtree and returns the new
    /// root hash, the equivalent of `ReplaceRootNode`.
    ///
    /// Matches Go exactly: fees are not adjusted, size_in_bytes is
    /// increased, and any previously built node index is left untouched.
    pub fn replace_root_node(
        &mut self,
        node: &Hash,
        fee: u64,
        size_in_bytes: u64,
    ) -> Option<Hash> {
        let new_node = Node {
            hash: *node,
            fee,
            size_in_bytes,
        };

        if self.nodes.len() < 1 {
            self.nodes.push(new_node);
        } else {
            self.nodes.as_mut_slice()[0] = new_node;
        }

        self.reset_root_hash();
        self.size_in_bytes += size_in_bytes;

        self.root_hash()
    }

    /// Adds a Node to the subtree, the equivalent of `AddSubtreeNode` (and,
    /// since `&mut self` already guarantees exclusivity, of
    /// `AddSubtreeNodeWithoutLock` minus that variant's missing placeholder
    /// check — see [`Subtree::add_subtree_node_unchecked`]).
    pub fn add_subtree_node(&mut self, node: Node) -> Result<()> {
        if self.nodes.len() + 1 > self.tree_size {
            return Err(Error::SubtreeFull);
        }

        if node.hash == COINBASE_PLACEHOLDER_HASH {
            return Err(Error::CoinbasePlaceholderMisuse);
        }

        self.push_node(node);

        Ok(())
    }

    /// Adds a Node to the subtree without the coinbase-placeholder check,
    /// the behavioral equivalent of Go's `AddSubtreeNodeWithoutLock` (which
    /// skips that check).
    pub fn add_subtree_node_unchecked(&mut self, node: Node) -> Result<()> {
        if self.nodes.len() + 1 > self.tree_size {
            return Err(Error::SubtreeFull);
        }

        self.push_node(node);

        Ok(())
    }

    /// Adds a coinbase placeholder node to the (empty) subtree, the
    /// equivalent of `AddCoinbaseNode`.
    pub fn add_coinbase_node(&mut self) -> Result<()> {
        if self.nodes.len() != 0 {
            return Err(Error::SubtreeNotEmpty);
        }

        self.nodes.push(Node {
            hash: COINBASE_PLACEHOLDER_HASH,
            fee: 0,
            size_in_bytes: 0,
        });

        self.reset_root_hash();
        self.fees = 0;
        self.size_in_bytes = 0;

        Ok(())
    }

    /// Adds a conflicting node, which must already be present in the
    /// subtree. The equivalent of `AddConflictingNode`.
    pub fn add_conflicting_node(&mut self, new_conflicting_node: Hash) -> Result<()> {
        // check the conflicting node is actually in the subtree
        let found = self
            .nodes
            .as_slice()
            .iter()
            .any(|n| n.hash == new_conflicting_node);

        if !found {
            return Err(Error::ConflictingNodeNotInSubtree);
        }

        // check whether the conflicting node has already been added
        if self.conflicting_nodes.contains(&new_conflicting_node) {
            return Ok(());
        }

        self.conflicting_nodes.push(new_conflicting_node);

        Ok(())
    }

    /// Adds a node to the subtree, the equivalent of `AddNode`.
    pub fn add_node(&mut self, node: Hash, fee: u64, size_in_bytes: u64) -> Result<()> {
        if self.nodes.len() + 1 > self.tree_size {
            return Err(Error::SubtreeFull);
        }

        if node == COINBASE_PLACEHOLDER_HASH {
            return Err(Error::CoinbasePlaceholderMisuse);
        }

        self.push_node(Node {
            hash: node,
            fee,
            size_in_bytes,
        });

        Ok(())
    }

    /// Removes the node at the given index, the equivalent of
    /// `RemoveNodeAtIndex`.
    pub fn remove_node_at_index(&mut self, index: usize) -> Result<()> {
        if index >= self.nodes.len() {
            return Err(Error::IndexOutOfRange);
        }

        let node = self.nodes.as_slice()[index];

        self.fees -= node.fee;
        self.size_in_bytes -= node.size_in_bytes;

        self.nodes.remove(index);
        self.reset_root_hash();

        if let Some(index_map) = self
            .node_index
            .get_mut()
            .expect("node_index lock poisoned")
            .as_mut()
        {
            index_map.remove(&node.hash);
        }

        Ok(())
    }

    fn push_node(&mut self, node: Node) {
        self.nodes.push(node);
        self.reset_root_hash();
        self.fees += node.fee;
        self.size_in_bytes += node.size_in_bytes;

        if self.nodes.len() > self.capacity {
            self.capacity = self.nodes.len();
        }

        let len = self.nodes.len();
        if let Some(index_map) = self
            .node_index
            .get_mut()
            .expect("node_index lock poisoned")
            .as_mut()
        {
            // node index map exists, add the node to it
            index_map.insert(node.hash, len - 1);
        }
    }

    fn reset_root_hash(&mut self) {
        *self.root_hash.get_mut().expect("root_hash lock poisoned") = None;
    }

    // ------------------------------------------------------------------
    // Root hash and merkle proofs
    // ------------------------------------------------------------------

    /// Calculates (and caches) the root hash of the subtree, the equivalent
    /// of `RootHash`. Returns None for an empty subtree.
    pub fn root_hash(&self) -> Option<Hash> {
        if let Some(h) = *self.root_hash.read().expect("root_hash lock poisoned") {
            return Some(h);
        }

        if self.nodes.len() == 0 {
            return None;
        }

        let store = build_merkle_tree_store_from_bytes(self.nodes.as_slice()).ok()?;
        let root = *store.last()?;

        *self.root_hash.write().expect("root_hash lock poisoned") = Some(root);

        Some(root)
    }

    /// Computes the merkle root and lifts it to `target_height` by
    /// repeatedly hashing it with itself, the equivalent of
    /// `RootHashPadded`. Returns Ok(None) for an empty subtree.
    pub fn root_hash_padded(&self, target_height: usize) -> Result<Option<Hash>> {
        let length = self.length();
        if length == 0 {
            return Ok(None);
        }

        let actual_height = bits_len(length - 1) as usize;
        if target_height < actual_height {
            return Err(Error::TargetHeightTooSmall);
        }

        let mut root = self.root_hash().ok_or(Error::SubtreeNodesEmpty)?;

        for _ in 0..(target_height - actual_height) {
            let mut buf = [0u8; 64];
            buf[..32].copy_from_slice(&root.0);
            buf[32..].copy_from_slice(&root.0);
            root = Hash::double_sha256(&buf);
        }

        Ok(Some(root))
    }

    /// Returns the root hash the subtree would have if its root node were
    /// replaced, without mutating this subtree. The equivalent of
    /// `RootHashWithReplaceRootNode`.
    pub fn root_hash_with_replace_root_node(
        &self,
        node: &Hash,
        fee: u64,
        size_in_bytes: u64,
    ) -> Result<Hash> {
        let mut clone = self.duplicate();
        clone.replace_root_node(node, fee, size_in_bytes);

        let store = build_merkle_tree_store_from_bytes(clone.nodes.as_slice())?;

        store.last().copied().ok_or(Error::SubtreeNodesEmpty)
    }

    /// Returns the merkle proof for the node at the given index, the
    /// equivalent of `GetMerkleProof`.
    pub fn get_merkle_proof(&self, index: usize) -> Result<Vec<Hash>> {
        let nodes = self.nodes.as_slice();

        if index >= nodes.len() {
            return Err(Error::IndexOutOfRange);
        }

        let merkle_tree = build_merkle_tree_store_from_bytes(nodes)?;

        let height = ceil_log2(nodes.len());
        let total_length = (1usize << height) + merkle_tree.len();

        let mut tree_index_pos = 0usize;
        let mut tree_index = index;
        let mut proof = Vec::with_capacity(height as usize);

        for i in (1..=height).rev() {
            if i == height {
                // we are at the leaf level and read from the nodes array
                proof.push(get_leaf_sibling_hash(nodes, index));
            } else {
                let tree_pos =
                    calculate_tree_position(&merkle_tree, tree_index_pos, tree_index, total_length);
                proof.push(merkle_tree[tree_pos]);
                tree_index_pos += 1usize << i;
            }

            tree_index /= 2;
        }

        Ok(proof)
    }

    // ------------------------------------------------------------------
    // Lookup
    // ------------------------------------------------------------------

    /// Returns a TxMap of the subtree, mapping transaction hashes to their
    /// indices. The equivalent of `GetMap`.
    pub fn get_map(&self) -> Result<TxHashMap> {
        let nodes = self.nodes.as_slice();
        let mut m = TxHashMap::with_capacity(nodes.len());

        for (idx, node) in nodes.iter().enumerate() {
            m.put(node.hash, idx as u64)?;
        }

        Ok(m)
    }

    /// Returns the index of the node with the given hash, or None. The
    /// equivalent of `NodeIndex` (which returns -1 for not-found). Builds
    /// and caches a hash → index map on first use.
    pub fn node_index(&self, hash: &Hash) -> Option<usize> {
        {
            let guard = self.node_index.read().expect("node_index lock poisoned");

            if let Some(index_map) = guard.as_ref() {
                return index_map.get(hash).copied();
            }
        }

        let mut guard = self.node_index.write().expect("node_index lock poisoned");

        let index_map = guard.get_or_insert_with(|| {
            let nodes = self.nodes.as_slice();
            let mut m = HashMap::with_capacity(nodes.len());

            for (idx, node) in nodes.iter().enumerate() {
                m.insert(node.hash, idx);
            }

            m
        });

        index_map.get(hash).copied()
    }

    /// Checks if the subtree contains a node with the given hash, the
    /// equivalent of `HasNode`.
    pub fn has_node(&self, hash: &Hash) -> bool {
        self.node_index(hash).is_some()
    }

    /// Returns the node with the given hash, the equivalent of `GetNode`.
    pub fn get_node(&self, hash: &Hash) -> Result<Node> {
        match self.node_index(hash) {
            Some(idx) => Ok(self.nodes.as_slice()[idx]),
            None => Err(Error::NodeNotFound),
        }
    }

    /// Returns the nodes in this subtree that are not present in the given
    /// TxMap, the equivalent of `Difference`.
    pub fn difference<M: TxMap + ?Sized>(&self, ids: &M) -> Result<Vec<Node>> {
        let mut diff = Vec::with_capacity(1_000);

        for node in self.nodes.as_slice() {
            if !ids.exists(&node.hash) {
                diff.push(*node);
            }
        }

        Ok(diff)
    }

    // ------------------------------------------------------------------
    // Copying
    // ------------------------------------------------------------------

    /// Creates a deep copy of the subtree (always heap-backed), the
    /// equivalent of `Duplicate`. The cached root hash and tree size carry
    /// over; the node index does not.
    pub fn duplicate(&self) -> Subtree {
        let nodes: Vec<Node> = self.nodes.as_slice().to_vec();
        let capacity = nodes.len();

        Subtree {
            height: self.height,
            fees: self.fees,
            size_in_bytes: self.size_in_bytes,
            fee_hash: self.fee_hash,
            conflicting_nodes: self.conflicting_nodes.clone(),
            nodes: NodeStorage::Heap(nodes),
            root_hash: RwLock::new(*self.root_hash.read().expect("root_hash lock poisoned")),
            tree_size: self.tree_size,
            capacity,
            node_index: RwLock::new(None),
        }
    }

    // ------------------------------------------------------------------
    // Serialization
    // ------------------------------------------------------------------

    /// Serializes the subtree, the equivalent of `Serialize`.
    ///
    /// Wire format (all integers little-endian):
    /// root hash (32) | fees (8) | sizeInBytes (8) | numNodes (8) |
    /// numNodes × (hash 32 | fee 8 | sizeInBytes 8) |
    /// numConflicting (8) | numConflicting × hash (32)
    pub fn serialize(&self) -> Result<Vec<u8>> {
        let nodes = self.nodes.as_slice();

        // Go dereferences a nil root hash pointer here for an empty
        // subtree; we return an error instead.
        let root = self.root_hash().ok_or(Error::SubtreeNodesEmpty)?;

        let mut buf = Vec::with_capacity(
            32 + 8 + 8 + 8 + nodes.len() * 48 + 8 + self.conflicting_nodes.len() * 32,
        );

        buf.extend_from_slice(&root.0);
        buf.extend_from_slice(&self.fees.to_le_bytes());
        buf.extend_from_slice(&self.size_in_bytes.to_le_bytes());
        buf.extend_from_slice(&(nodes.len() as u64).to_le_bytes());

        for node in nodes {
            buf.extend_from_slice(&node.hash.0);
            buf.extend_from_slice(&node.fee.to_le_bytes());
            buf.extend_from_slice(&node.size_in_bytes.to_le_bytes());
        }

        buf.extend_from_slice(&(self.conflicting_nodes.len() as u64).to_le_bytes());

        for hash in &self.conflicting_nodes {
            buf.extend_from_slice(&hash.0);
        }

        Ok(buf)
    }

    /// Serializes only the node hashes, the equivalent of `SerializeNodes`.
    pub fn serialize_nodes(&self) -> Result<Vec<u8>> {
        let nodes = self.nodes.as_slice();
        let mut buf = Vec::with_capacity(nodes.len() * 32);

        for node in nodes {
            buf.extend_from_slice(&node.hash.0);
        }

        Ok(buf)
    }
}

impl Clone for Subtree {
    fn clone(&self) -> Self {
        self.duplicate()
    }
}

impl std::fmt::Debug for Subtree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subtree")
            .field("height", &self.height)
            .field("fees", &self.fees)
            .field("size_in_bytes", &self.size_in_bytes)
            .field("length", &self.length())
            .field("size", &self.size())
            .field("conflicting_nodes", &self.conflicting_nodes.len())
            .field("mmap_backed", &self.is_mmap_backed())
            .finish()
    }
}

/// Returns the hash of the sibling node at the leaf level, the equivalent
/// of `getLeafSiblingHash`: even indices pair with index+1 (duplicating the
/// last node when out of bounds, per Bitcoin convention), odd indices pair
/// with index-1.
fn get_leaf_sibling_hash(nodes: &[Node], index: usize) -> Hash {
    if index % 2 == 0 {
        if index + 1 >= nodes.len() {
            return nodes[index].hash;
        }

        return nodes[index + 1].hash;
    }

    nodes[index - 1].hash
}

/// Calculates the tree position for the merkle proof sibling, the
/// equivalent of `calculateTreePosition`.
fn calculate_tree_position(
    merkle_tree: &[Hash],
    tree_index_pos: usize,
    tree_index: usize,
    total_length: usize,
) -> usize {
    let tree_pos = tree_index_pos + tree_index;

    if tree_pos % 2 == 0 {
        if total_length > tree_pos + 1 && merkle_tree[tree_pos + 1] != Hash::ZERO {
            return tree_pos + 1;
        }
    } else if merkle_tree[tree_pos - 1] != Hash::ZERO {
        return tree_pos - 1;
    }

    tree_pos
}

/// Deserializes only the node hashes from a serialized subtree, the
/// equivalent of the free function `DeserializeNodesFromReader`. Returns the
/// concatenated 32-byte hashes of all leaves.
pub fn deserialize_nodes_from_reader<R: Read>(reader: R) -> Result<Vec<u8>> {
    let mut buf = BufReader::with_capacity(READ_BUF_SIZE, reader);

    // root (32) + fees (8) + sizeInBytes (8) + number of leaves (8)
    let mut header = [0u8; HASH_SIZE + 24];
    read_full(&mut buf, &mut header, "subtree root information")?;

    let num_leaves =
        u64::from_le_bytes(header[HASH_SIZE + 16..HASH_SIZE + 24].try_into().expect("8 bytes"))
            as usize;

    let mut subtree_bytes =
        Vec::with_capacity(num_leaves.min(MAX_PREALLOC_NODES) * HASH_SIZE);

    let mut node_buf = [0u8; HASH_SIZE + 16];
    for _ in 0..num_leaves {
        read_full(&mut buf, &mut node_buf, "subtree node information")?;
        subtree_bytes.extend_from_slice(&node_buf[..HASH_SIZE]);
    }

    Ok(subtree_bytes)
}

/// Deserializes only the conflicting nodes from a serialized subtree, the
/// equivalent of `DeserializeSubtreeConflictingFromReader`.
pub fn deserialize_subtree_conflicting_from_reader<R: Read>(reader: R) -> Result<Vec<Hash>> {
    let mut buf = BufReader::with_capacity(READ_BUF_SIZE, reader);

    // skip root hash (32), fees (8), sizeInBytes (8)
    let mut skip = [0u8; 48];
    read_full(&mut buf, &mut skip, "subtree header")?;

    let mut bytes8 = [0u8; 8];
    read_full(&mut buf, &mut bytes8, "number of leaves")?;
    let num_leaves = u64::from_le_bytes(bytes8) as usize;

    // skip the nodes
    let mut node_buf = [0u8; 48];
    for _ in 0..num_leaves {
        read_full(&mut buf, &mut node_buf, "subtree node")?;
    }

    deserialize_conflicting_nodes(&mut buf)
}

/// Reads the conflicting-nodes section, the equivalent of
/// `deserializeConflictingNodes`.
fn deserialize_conflicting_nodes<R: Read>(buf: &mut R) -> Result<Vec<Hash>> {
    let mut bytes8 = [0u8; 8];
    read_full(buf, &mut bytes8, "number of conflicting nodes")?;

    let num_conflicting = u64::from_le_bytes(bytes8) as usize;

    let mut conflicting = Vec::with_capacity(num_conflicting.min(MAX_PREALLOC_NODES));

    let mut hash = [0u8; HASH_SIZE];
    for _ in 0..num_conflicting {
        read_full(buf, &mut hash, "conflicting node")?;
        conflicting.push(Hash(hash));
    }

    Ok(conflicting)
}
