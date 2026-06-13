//! Node storage backing for a Subtree: an ordinary heap Vec, or a
//! file-backed mmap region. The port of go-subtree's mmap_store.go /
//! mmap_unix.go / mmap_windows.go (memmap2 covers both platforms).

use crate::errors::{Error, Result};
use crate::subtree::Node;

/// The size of a Node in bytes. Node is `#[repr(C)]` with no padding:
/// a 32-byte hash plus two u64s.
#[cfg(feature = "mmap")]
pub(crate) const NODE_SIZE: usize = std::mem::size_of::<Node>();

pub(crate) enum NodeStorage {
    Heap(Vec<Node>),
    #[cfg(feature = "mmap")]
    Mmap(MmapNodes),
}

impl NodeStorage {
    pub(crate) fn as_slice(&self) -> &[Node] {
        match self {
            NodeStorage::Heap(v) => v,
            #[cfg(feature = "mmap")]
            NodeStorage::Mmap(m) => m.as_slice(),
        }
    }

    pub(crate) fn as_mut_slice(&mut self) -> &mut [Node] {
        match self {
            NodeStorage::Heap(v) => v,
            #[cfg(feature = "mmap")]
            NodeStorage::Mmap(m) => m.as_mut_slice(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            NodeStorage::Heap(v) => v.len(),
            #[cfg(feature = "mmap")]
            NodeStorage::Mmap(m) => m.len,
        }
    }

    pub(crate) fn push(&mut self, node: Node) {
        match self {
            NodeStorage::Heap(v) => v.push(node),
            #[cfg(feature = "mmap")]
            NodeStorage::Mmap(m) => m.push(node),
        }
    }

    /// Removes the node at `index`, shifting later nodes left, matching Go's
    /// `append(nodes[:index], nodes[index+1:]...)`.
    pub(crate) fn remove(&mut self, index: usize) {
        match self {
            NodeStorage::Heap(v) => {
                v.remove(index);
            }
            #[cfg(feature = "mmap")]
            NodeStorage::Mmap(m) => m.remove(index),
        }
    }

    pub(crate) fn is_mmap_backed(&self) -> bool {
        match self {
            NodeStorage::Heap(_) => false,
            #[cfg(feature = "mmap")]
            NodeStorage::Mmap(_) => true,
        }
    }
}

/// A file-backed mmap region storing Node data, the equivalent of
/// `mmapNodeStore`. The backing file is created in the given directory and
/// removed when the storage is dropped (Go requires an explicit Close; Rust
/// does it on Drop, and `Subtree::close` drops it eagerly).
#[cfg(feature = "mmap")]
#[derive(Debug)]
pub(crate) struct MmapNodes {
    mmap: memmap2::MmapMut,
    len: usize,
    capacity: usize,
    // Held for its Drop: removes the backing file. The mmap itself stays
    // valid for the lifetime of the `mmap` field regardless of file deletion
    // order on unix; on Windows NamedTempFile deletion happens after munmap
    // because fields drop in declaration order (mmap first).
    _file: tempfile::NamedTempFile,
}

#[cfg(feature = "mmap")]
impl MmapNodes {
    /// Creates a file-backed mmap region sized for `capacity` nodes in `dir`,
    /// the equivalent of `newFileBackedMmapNodes`. The returned storage has
    /// len = 0.
    pub(crate) fn new(capacity: usize, dir: &std::path::Path) -> Result<MmapNodes> {
        if capacity == 0 {
            return Err(Error::CapacityNotPositive(capacity));
        }

        let size = capacity
            .checked_mul(NODE_SIZE)
            .ok_or(Error::CapacityNotPositive(capacity))?;

        let file = tempfile::Builder::new()
            .prefix("subtree-nodes-")
            .tempfile_in(dir)
            .map_err(Error::Mmap)?;

        file.as_file().set_len(size as u64).map_err(Error::Mmap)?;

        // SAFETY: the file is owned by this struct and lives as long as the
        // mapping; the region is sized to `size` bytes.
        let mmap = unsafe { memmap2::MmapMut::map_mut(file.as_file()).map_err(Error::Mmap)? };

        Ok(MmapNodes {
            mmap,
            len: 0,
            capacity,
            _file: file,
        })
    }

    fn as_slice(&self) -> &[Node] {
        // SAFETY: Node is repr(C), Copy, contains no pointers and has no
        // invalid bit patterns; the mmap region is page-aligned (stricter
        // than Node's 8-byte alignment) and sized for `capacity` nodes,
        // of which the first `len` have been initialized via push.
        unsafe { std::slice::from_raw_parts(self.mmap.as_ptr() as *const Node, self.len) }
    }

    fn as_mut_slice(&mut self) -> &mut [Node] {
        // SAFETY: as for as_slice; we hold &mut self so the region is
        // exclusively borrowed.
        unsafe { std::slice::from_raw_parts_mut(self.mmap.as_mut_ptr() as *mut Node, self.len) }
    }

    pub(crate) fn push(&mut self, node: Node) {
        assert!(
            self.len < self.capacity,
            "mmap-backed node storage overflow: capacity {}",
            self.capacity
        );

        // SAFETY: index len is within the mapped region (len < capacity).
        unsafe {
            let ptr = (self.mmap.as_mut_ptr() as *mut Node).add(self.len);
            ptr.write(node);
        }

        self.len += 1;
    }

    fn remove(&mut self, index: usize) {
        assert!(index < self.len);

        let slice = self.as_mut_slice();
        slice.copy_within(index + 1.., index);
        self.len -= 1;
    }
}

#[cfg(all(test, feature = "mmap"))]
mod tests {
    use super::*;
    use crate::hash::Hash;

    #[test]
    fn node_is_48_bytes_and_pod() {
        assert_eq!(NODE_SIZE, 48);
        assert_eq!(std::mem::align_of::<Node>(), 8);
    }

    #[test]
    fn mmap_push_read_remove() {
        let dir = std::env::temp_dir();
        let mut m = MmapNodes::new(4, &dir).unwrap();

        for i in 0..4u8 {
            m.push(Node {
                hash: Hash([i; 32]),
                fee: i as u64,
                size_in_bytes: (i as u64) * 10,
            });
        }

        assert_eq!(m.len, 4);
        assert_eq!(m.as_slice()[2].hash, Hash([2; 32]));
        assert_eq!(m.as_slice()[3].fee, 3);

        m.remove(1);

        assert_eq!(m.len, 3);
        assert_eq!(m.as_slice()[1].hash, Hash([2; 32]));
        assert_eq!(m.as_slice()[2].hash, Hash([3; 32]));
    }

    #[test]
    fn mmap_zero_capacity_errors() {
        let err = MmapNodes::new(0, &std::env::temp_dir()).unwrap_err();

        assert!(matches!(err, Error::CapacityNotPositive(0)));
    }

    #[test]
    fn backing_file_removed_on_drop() {
        let dir = std::env::temp_dir();
        let m = MmapNodes::new(4, &dir).unwrap();
        let path = m._file.path().to_path_buf();

        assert!(path.exists());
        drop(m);
        assert!(!path.exists());
    }
}
