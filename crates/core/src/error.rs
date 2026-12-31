//! What a region shows when it cannot give a result (MTH-12).

use std::fmt;

use crate::units::Overflow;

/// The kind of failure, for tests and for choosing how to show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// Something is still missing, such as an empty denominator.
    Incomplete,
    Syntax,
    /// Beyond a size or nesting limit (SEC-05).
    TooComplex,
    UnknownUnit,
    /// A name or function that does not exist here.
    UnknownName,
    /// Units that do not fit together (UNT-02).
    Dimension,
    /// A temperature that could be read in two ways (UNT-06).
    Temperature,
    /// No finite real value, such as 1/0.
    Undefined,
    /// A numeric method found no result it can trust (MTH-16).
    NoConvergence,
    /// Uses a name whose definition failed.
    Blocked,
    /// Took longer than the time limit (SEC-04).
    TimedOut,
    /// A panic: a fault in this program (REL-02).
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathError {
    pub code: ErrorCode,
    /// Plain language, for the author of the document.
    pub message: String,
}

impl MathError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> MathError {
        let message = message.into();
        MathError { code, message }
    }
}

impl fmt::Display for MathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for MathError {}

impl From<Overflow> for MathError {
    fn from(overflow: Overflow) -> MathError {
        MathError::new(ErrorCode::TooComplex, overflow.to_string())
    }
}
