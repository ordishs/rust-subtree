use thiserror::Error;

/// Errors for the subtree crate. Each variant corresponds to a sentinel
/// error in go-subtree's errors.go (with the same message text), plus a few
/// variants covering conditions that Go surfaces as wrapped I/O errors or
/// recovered panics.
#[derive(Error, Debug)]
pub enum Error {
    // Range and bounds errors
    #[error("index out of range")]
    IndexOutOfRange,

    #[error("transaction index out of bounds")]
    TxIndexOutOfBounds,

    // Validation errors
    /// Unreachable through the public API (heights are unsigned in Rust);
    /// kept for 1:1 parity with go-subtree's sentinel list.
    #[error("height must be at least 0")]
    HeightNegative,

    #[error("numberOfLeaves must be a power of two")]
    NotPowerOfTwo,

    #[error("subtree is full")]
    SubtreeFull,

    #[error("subtree is nil")]
    SubtreeNil,

    #[error("subtree should be empty before adding a coinbase node")]
    SubtreeNotEmpty,

    #[error("subtree nodes slice is empty")]
    SubtreeNodesEmpty,

    #[error("no subtrees available")]
    NoSubtreesAvailable,

    #[error("coinbase placeholder node should be added with add_coinbase_node")]
    CoinbasePlaceholderMisuse,

    #[error("conflicting node is not in the subtree")]
    ConflictingNodeNotInSubtree,

    #[error("node not found")]
    NodeNotFound,

    #[error("target height is smaller than the subtree's actual height")]
    TargetHeightTooSmall,

    // Data mismatch errors
    #[error("parent tx hashes and indexes length mismatch")]
    ParentTxHashesMismatch,

    #[error("transaction hash does not match subtree node hash")]
    TxHashMismatch,

    #[error("subtree length does not match tx data length")]
    SubtreeLengthMismatch,

    // Serialization errors
    #[error("cannot serialize, subtree is not set")]
    CannotSerializeSubtreeNotSet,

    #[error("read error")]
    ReadError,

    #[error("transaction is nil, cannot serialize")]
    TransactionNil,

    #[error("error writing transaction: {0}")]
    TransactionWrite(#[source] std::io::Error),

    #[error("error reading transaction at index {index}: {source}")]
    TransactionRead {
        index: usize,
        #[source]
        source: Box<Error>,
    },

    // Mmap errors
    #[error("capacity must be positive: got {0}")]
    CapacityNotPositive(usize),

    #[error("mmap allocation failed: {0}")]
    Mmap(#[source] std::io::Error),

    // Hash errors (chainhash equivalents)
    #[error("invalid hash length: got {0} bytes, want 32")]
    InvalidHashLength(usize),

    #[error("invalid hash string")]
    InvalidHashString,

    /// Clean end-of-stream: zero bytes were available where a field was
    /// expected. The equivalent of Go's io.EOF as returned by io.ReadFull
    /// when nothing was read. Streaming readers treat this as a normal
    /// end-of-data signal.
    #[error("EOF")]
    Eof,

    /// The stream ended part-way through a field, the equivalent of Go's
    /// io.ErrUnexpectedEOF.
    #[error("unexpected EOF while reading {0}")]
    UnexpectedEof(&'static str),

    /// An I/O error with context describing what was being read or written,
    /// mirroring go-subtree's wrapped fmt.Errorf I/O errors.
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },

    /// Integer conversion failure, the equivalent of go-safe-conversion errors.
    #[error("integer conversion out of range")]
    Conversion,
}

impl Error {
    /// Returns true if this error represents a clean end-of-stream,
    /// the equivalent of Go's `errors.Is(err, io.EOF)`.
    pub fn is_eof(&self) -> bool {
        matches!(self, Error::Eof)
    }

    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Error {
        Error::Io {
            context: context.into(),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
