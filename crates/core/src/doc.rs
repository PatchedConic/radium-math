//! Document model (plan Section 12). M3-T1 adds the rest of it.

/// A block's permanent number (FIL-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId(pub u64);
