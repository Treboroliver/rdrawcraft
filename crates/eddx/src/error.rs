//! Errors and limits for reading `.eddx` files.

use std::fmt;

/// Why an `.eddx` file could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The bytes are not an `.eddx` diagram: the engine should try the next reader.
    NotMine,
    /// The file is damaged or not valid XML / ZIP.
    Damaged,
    /// The file exceeds a size, depth, or memory budget.
    TooBig,
}

/// An error returned while reading an `.eddx` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EddxError {
    pub kind: ErrorKind,
    pub class: &'static str,
    pub words: String,
}

impl EddxError {
    pub fn not_mine(words: impl Into<String>) -> Self {
        Self { kind: ErrorKind::NotMine, class: "eddx_not_mine", words: words.into() }
    }

    pub fn damaged(class: &'static str, words: impl Into<String>) -> Self {
        Self { kind: ErrorKind::Damaged, class, words: words.into() }
    }

    pub fn too_big(class: &'static str, words: impl Into<String>) -> Self {
        Self { kind: ErrorKind::TooBig, class, words: words.into() }
    }
}

impl fmt::Display for EddxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words)
    }
}

impl std::error::Error for EddxError {}

/// Memory and structural limits for reading an `.eddx` file.
#[derive(Clone, Debug)]
pub struct Limits {
    pub container: rdrawcraft_container::Limits,
    pub max_pages: usize,
    pub max_shapes_per_page: usize,
    pub max_model_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            container: rdrawcraft_container::Limits::default(),
            max_pages: 256,
            max_shapes_per_page: 50_000,
            max_model_bytes: 256 << 20,
        }
    }
}
