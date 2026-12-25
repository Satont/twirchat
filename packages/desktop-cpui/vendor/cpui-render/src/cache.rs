//! A fast hasher, a generational cache and the stroke mask cache.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::f32::consts::TAU;
use std::hash::{BuildHasherDefault, Hash, Hasher};

use crate::draw::canvas::{IRect, Stroke, stroke_area};
use crate::vector::{VectorScratch, rasterize_stroke_mask};

/// `FxHash`, for small internal keys that need no collision resistance.
#[derive(Default, Clone, Copy)]
pub(crate) struct FxHasher {
    hash: u64,
}

impl FxHasher {
    /// The golden ratio's fraction in 64 bits.
    const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

    #[inline]
    fn add(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(Self::SEED);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for &chunk in chunks {
            self.add(u64::from_le_bytes(chunk));
        }
        for &b in rest {
            self.add(u64::from(b));
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }

    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.add(u64::from(i));
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(u64::from(i));
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
}

pub(crate) type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

/// A cache that evicts by generation.
///
/// Rotating drops the old generation and demotes the new one; entries used again move back. With
/// per-frame rotation, mid-frame rotation waits for `FRAME_SLACK` times `cap`, to keep entries
/// this frame needs.
pub(crate) struct Generations<K, V> {
    new: FastMap<K, V>,
    old: FastMap<K, V>,
    /// Estimated bytes in `new`.
    bytes: usize,
    /// Soft byte limit of a generation.
    cap: usize,
    /// Rotation limit in `get_or_insert_with`.
    hard: usize,
}

/// Multiple of `cap` that forces rotation mid-frame, bounding memory.
const FRAME_SLACK: usize = 4;

impl<K: Hash + Eq + Copy, V> Generations<K, V> {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            new: FastMap::default(),
            old: FastMap::default(),
            bytes: 0,
            cap,
            hard: cap,
        }
    }

    /// Like `new`, rotating per frame: call [`Generations::new_frame`] at each start.
    pub(crate) fn per_frame(cap: usize) -> Self {
        Self {
            hard: cap * FRAME_SLACK,
            ..Self::new(cap)
        }
    }

    /// Raises or lowers the soft generation byte limit, keeping the same mid-frame slack factor.
    pub(crate) fn set_cap(&mut self, cap: usize) {
        let slack = (self.hard / self.cap.max(1)).max(1);
        self.cap = cap;
        self.hard = cap * slack;
    }

    /// Rotates if the new generation exceeds `cap`.
    pub(crate) fn new_frame(&mut self) {
        if self.bytes > self.cap {
            self.swap();
        }
    }

    fn swap(&mut self) {
        std::mem::swap(&mut self.old, &mut self.new);
        // Cleared rather than replaced, so that it does not grow again from nothing.
        self.new.clear();
        self.bytes = 0;
        // One spike would otherwise keep its bucket table for good; one far larger than the
        // generation that replaced it is replaced, and a fitting one is allocated when needed.
        if self.new.capacity() > 256 && self.new.capacity() > 4 * self.old.capacity().max(64) {
            self.new = FastMap::default();
        }
    }

    /// Drops both generations.
    pub(crate) fn clear(&mut self) {
        self.new = FastMap::default();
        self.old = FastMap::default();
        self.bytes = 0;
    }

    /// Returns the entry for `key`, creating it with `make` if absent.
    ///
    /// `cost` is its size in bytes. Rotation happens first, so the returned entry stays cached.
    pub(crate) fn get_or_insert_with(
        &mut self,
        key: K,
        cost: impl FnOnce(&V) -> usize,
        make: impl FnOnce() -> V,
    ) -> &mut V {
        if self.bytes > self.hard {
            self.swap();
        }
        match self.new.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let value = self.old.remove(&key).unwrap_or_else(make);
                self.bytes += cost(&value);
                entry.insert(value)
            }
        }
    }
}

/// Soft byte limit of a stroke mask generation.
const STROKE_CACHE_BYTES: usize = 512 << 10;

/// Largest cached mask in pixels; larger strokes rarely repeat.
const STROKE_CACHE_MAX_PIXELS: usize = 64 * 64;

/// Steps per physical pixel when quantizing coordinates.
const QUANTUM: f32 = 64.0;

/// Steps per radian: under 1/64 pixel apart at radius 64.
const ANGLE_QUANTUM: f32 = 4096.0;

struct StrokeMask {
    /// Quantized width and shapes, relative to the mask origin, to detect hash collisions.
    key: Box<[i32]>,
    /// Width and height in physical pixels.
    size: (i32, i32),
    /// Coverage bytes in rows.
    data: Box<[u8]>,
}

/// Coverage masks of icon strokes.
///
/// Coverage depends only on the quantized shape relative to whole pixels, not on color, so
/// drawing a mask matches direct stroking.
pub(crate) struct StrokeCache {
    /// Keyed by the hash of the quantized shape.
    masks: Generations<u64, StrokeMask>,
    /// Scratch for the quantized shape.
    scratch: Vec<i32>,
}

impl StrokeCache {
    pub(crate) fn new() -> Self {
        Self {
            masks: Generations::new(STROKE_CACHE_BYTES),
            scratch: Vec::new(),
        }
    }

    /// Returns the mask of `shapes` at pen `width` and its canvas position in physical pixels.
    ///
    /// `None` (stroke directly) if `shapes` is empty or too large for `STROKE_CACHE_MAX_PIXELS`.
    pub(crate) fn get(
        &mut self,
        shapes: &[Stroke],
        width: f32,
        scale: f32,
        vector: &mut VectorScratch,
    ) -> Option<(IRect, &[u8])> {
        let area = stroke_area(shapes, width, scale)?;
        if area.pixels() > STROKE_CACHE_MAX_PIXELS {
            return None;
        }

        let (ox, oy) = (area.x0 as f32, area.y0 as f32);
        let q = |v: f32| (v * QUANTUM).round() as i32;
        let (qx, qy) = (|x: f32| q(x * scale - ox), |y: f32| q(y * scale - oy));
        let key = &mut self.scratch;
        key.clear();
        key.push(q(width * scale));
        for &shape in shapes {
            // A spinner's arcs come round again every turn.
            match shape.wrapped() {
                Stroke::Line(x0, y0, x1, y1) => key.extend([0, qx(x0), qy(y0), qx(x1), qy(y1)]),
                Stroke::Circle(cx, cy, r) => key.extend([1, qx(cx), qy(cy), q(r * scale)]),
                Stroke::Arc(cx, cy, r, from, to) => {
                    let a = |v: f32| (v * ANGLE_QUANTUM).round() as i32;
                    let span = (to - from).clamp(0.0, TAU);
                    key.extend([2, qx(cx), qy(cy), q(r * scale), a(from), a(span)]);
                }
            }
        }
        let mut hasher = FxHasher::default();
        key.hash(&mut hasher);

        let mut rasterize = |key: &[i32]| StrokeMask {
            key: key.into(),
            size: (area.x1 - area.x0, area.y1 - area.y0),
            data: rasterize_stroke_mask(shapes, width, scale, area, vector),
        };
        let cost = |m: &StrokeMask| {
            m.data.len() + m.key.len() * 4 + std::mem::size_of::<(u64, StrokeMask)>()
        };
        let mask = self.masks.get_or_insert_with(hasher.finish(), cost, || rasterize(key));
        // Hash collision: replace the mask.
        if *mask.key != **key {
            *mask = rasterize(key);
        }
        // Equal quantized shapes may differ by a pixel in extent; that edge has no coverage.
        let at = IRect::new(area.x0, area.y0, mask.size.0, mask.size.1);
        Some((at, &mask.data))
    }
}

#[cfg(test)]
mod tests;
