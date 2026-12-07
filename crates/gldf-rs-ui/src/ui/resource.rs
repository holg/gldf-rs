//! Big data stays out of the tree: a node names a resource by id and
//! revision, the renderer fetches it when the revision changes.

use serde::{Deserialize, Serialize};

/// A resource as a node names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResRef {
    pub id: String,
    /// Changes when the content does (at most 53 bits, see [`key_of`]).
    pub rev: u64,
}

/// What a renderer gets when it fetches a resource.
#[derive(Clone, Debug, PartialEq)]
pub enum Resource {
    /// Text with its media type (`image/svg+xml`, `text/plain` …).
    Text { mime: String, text: String },
    /// A file's bytes (`application/pdf`, `image/png` …).
    Bytes { mime: String, bytes: Vec<u8> },
    /// Straight RGBA pixels, row by row.
    Rgba {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
}

impl Resource {
    pub fn svg(text: impl Into<String>) -> Self {
        Resource::Text {
            mime: "image/svg+xml".into(),
            text: text.into(),
        }
    }

    pub fn text(text: impl Into<String>) -> Self {
        Resource::Text {
            mime: "text/plain".into(),
            text: text.into(),
        }
    }

    pub fn bytes(mime: impl Into<String>, bytes: Vec<u8>) -> Self {
        Resource::Bytes {
            mime: mime.into(),
            bytes,
        }
    }

    pub fn mime(&self) -> &str {
        match self {
            Resource::Text { mime, .. } | Resource::Bytes { mime, .. } => mime,
            Resource::Rgba { .. } => "image/x-rgba",
        }
    }
}

/// FNV-1a over bytes: the revision of a resource made from them, and the
/// hash of a node (stable across runs and platforms, unlike `DefaultHasher`).
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// A resource key from the values it depends on (`key_of(&(w, h, dark))`).
/// 53 bits: exact in renderers whose JSON numbers are doubles (Swift,
/// JavaScript).
pub fn key_of<T: std::hash::Hash>(value: &T) -> u64 {
    struct Fnv(u64);
    impl std::hash::Hasher for Fnv {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for b in bytes {
                self.0 ^= *b as u64;
                self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    value.hash(&mut h);
    std::hash::Hasher::finish(&h) >> 11
}
