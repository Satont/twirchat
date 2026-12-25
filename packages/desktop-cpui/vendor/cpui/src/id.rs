//! Widget ids, stable across frames: derived from the parent id and a position or explicit key.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hash, Hasher};

/// A widget id.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let first = ui.button("Previous").response();
/// let second = ui.button("Next").response();
/// assert_ne!(first.id(), second.id());
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub(crate) u64);

impl Id {
    pub(crate) const ROOT: Id = Id(0x9e37_79b9_7f4a_7c15);

    pub(crate) fn with(self, key: impl Hash) -> Id {
        let mut hasher = FxHasher(self.0);
        key.hash(&mut hasher);
        Id(hasher.finish())
    }
}

pub(crate) type IdMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

pub(crate) type IdSet<K> = HashSet<K, BuildHasherDefault<FxHasher>>;

/// `FxHash`: a 64-bit multiplicative hash that does not allocate.
#[derive(Default)]
pub(crate) struct FxHasher(pub(crate) u64);

impl Hasher for FxHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for &chunk in chunks {
            self.write_u64(u64::from_le_bytes(chunk));
        }
        for &b in rest {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }
}
