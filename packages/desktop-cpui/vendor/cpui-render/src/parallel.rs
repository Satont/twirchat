//! Row-band parallelism over the caller and a few lazily created helper threads.
//!
//! The pool runs one job at a time; jobs submitted meanwhile run serially on their submitter.
#![allow(unsafe_code)]

use std::ops::Range;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

/// Maximum threads, including the caller.
const MAX_THREADS: usize = 4;

/// Minimum work per band, in overwritten pixels.
const MIN_BAND_PIXELS: usize = 1 << 20;

/// Minimum pixels per band when moving rows.
const MIN_MOVE_PIXELS: usize = 1 << 20;

/// Most pixels saved where bands meet when moving rows.
const MAX_SEAM_PIXELS: usize = 1 << 20;

/// Start of a pixel buffer that threads write in disjoint parts.
struct Base(*mut u32);
// SAFETY: callers give each thread a disjoint part, as argued where they write.
unsafe impl Sync for Base {}
impl Base {
    /// Makes closures capture `Base` rather than the raw pointer.
    fn at(&self, offset: usize) -> *mut u32 {
        self.0.wrapping_add(offset)
    }
}

/// Helper stack size in bytes; helpers only run pixel loops.
const STACK_SIZE: usize = 256 << 10;

/// Calls `run` once for each index in `0..count`.
#[derive(Clone, Copy)]
struct Job {
    run: &'static (dyn Fn(usize) + Sync),
    count: usize,
}

/// The current job and its state.
#[derive(Default)]
struct Slot {
    job: Option<Job>,
    serial: u64,
    /// Helpers on the job.
    active: usize,
    /// A helper's panic payload, rethrown by the submitter.
    panic: Option<Box<dyn std::any::Any + Send>>,
}

struct Pool {
    slot: Mutex<Slot>,
    /// A new job.
    wake: Condvar,
    /// A helper left the job.
    idle: Condvar,
    /// Next unclaimed index.
    next: AtomicUsize,
    /// Held by the one submitter using the helpers.
    gate: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The pool and how many helpers it has; `None` with a single core or when no thread can be
/// created.
fn pool() -> Option<(&'static Pool, usize)> {
    static POOL: OnceLock<Option<(&'static Pool, usize)>> = OnceLock::new();
    *POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let wanted = cores.min(MAX_THREADS).saturating_sub(1);
        if wanted == 0 {
            return None;
        }
        let pool: &'static Pool = Box::leak(Box::new(Pool {
            slot: Mutex::default(),
            wake: Condvar::new(),
            idle: Condvar::new(),
            next: AtomicUsize::new(0),
            gate: Mutex::new(()),
        }));
        let spawned = |_: &usize| {
            let builder =
                std::thread::Builder::new().name("cpui-paint".to_owned()).stack_size(STACK_SIZE);
            builder.spawn(move || work(pool)).is_ok()
        };
        let helpers = (0..wanted).filter(spawned).count();
        (helpers > 0).then_some((pool, helpers))
    })
}

/// Returns the usable threads, creating helpers on first use.
pub(crate) fn threads() -> usize {
    pool().map_or(1, |(_, helpers)| helpers + 1)
}

fn claim(pool: &Pool, job: Job) {
    loop {
        let index = pool.next.fetch_add(1, Ordering::Relaxed);
        if index >= job.count {
            break;
        }
        (job.run)(index);
    }
}

fn work(pool: &'static Pool) {
    /// Decrements the count and notifies the submitter, even on panic.
    struct Leave(&'static Pool);
    impl Drop for Leave {
        fn drop(&mut self) {
            lock(&self.0.slot).active -= 1;
            self.0.idle.notify_all();
        }
    }

    let mut seen = 0;
    loop {
        let job = {
            let mut slot = lock(&pool.slot);
            loop {
                match slot.job {
                    Some(job) if slot.serial != seen => {
                        seen = slot.serial;
                        slot.active += 1;
                        break job;
                    }
                    _ => slot = pool.wake.wait(slot).unwrap_or_else(PoisonError::into_inner),
                }
            }
        };
        let _leave = Leave(pool);
        // Keep the helper alive; the submitter rethrows.
        let claimed = std::panic::catch_unwind(AssertUnwindSafe(|| claim(pool, job)));
        if let Err(payload) = claimed {
            lock(&pool.slot).panic.get_or_insert(payload);
        }
    }
}

/// Calls `f` for each index in `0..count` across threads and waits for all.
fn run(count: usize, f: &(dyn Fn(usize) + Sync)) {
    /// Withdraws the job and waits for helpers to leave.
    struct Finish<'p>(&'p Pool);
    impl Drop for Finish<'_> {
        fn drop(&mut self) {
            let mut slot = lock(&self.0.slot);
            slot.job = None;
            while slot.active > 0 {
                slot = (self.0.idle.wait(slot)).unwrap_or_else(PoisonError::into_inner);
            }
        }
    }

    let serial = || (0..count).for_each(f);
    let Some((pool, _)) = pool().filter(|_| count > 1) else {
        return serial();
    };
    let Ok(_gate) = pool.gate.try_lock() else {
        return serial();
    };
    // SAFETY: only the lifetime is extended. `Finish` withdraws the job and waits, even on panic,
    // for every helper holding it (they register under the `slot` lock before reading it), so `f`
    // stays valid while called.
    let run = unsafe {
        std::mem::transmute::<&(dyn Fn(usize) + Sync), &'static (dyn Fn(usize) + Sync)>(f)
    };
    let job = Job { run, count };
    pool.next.store(0, Ordering::Relaxed);
    {
        let mut slot = lock(&pool.slot);
        slot.job = Some(job);
        slot.serial += 1;
        slot.panic = None;
    }
    pool.wake.notify_all();
    let finish = Finish(pool);
    claim(pool, job);
    drop(finish);
    if let Some(payload) = lock(&pool.slot).panic.take() {
        std::panic::resume_unwind(payload);
    }
}

/// Splits `px`, rows of `stride` pixels, into at most `threads` row bands and calls
/// `f(first_row, band)` for each.
///
/// `work` is in overwritten pixels and limits the band count to `work / MIN_BAND_PIXELS`. A
/// single band runs on the caller.
pub(crate) fn bands(
    px: &mut [u32],
    stride: usize,
    threads: usize,
    work: usize,
    f: impl Fn(usize, &mut [u32]) + Sync,
) {
    let rows = px.len().checked_div(stride).unwrap_or(0);
    let count = threads.min(work / MIN_BAND_PIXELS).min(rows);
    if count <= 1 {
        return f(0, px);
    }
    let per = rows.div_ceil(count);
    let (base, len) = (Base(px.as_mut_ptr()), px.len());
    run(count, &|index| {
        let start = index * per * stride;
        // The last band takes the remainder.
        let end = if index + 1 == count {
            len
        } else {
            ((index + 1) * per * stride).min(len)
        };
        if start >= end {
            return;
        }
        // SAFETY: `px` is exclusively borrowed until `run` returns. Indices are claimed once,
        // and each `start..end` lies within `px`, disjoint from the others, so no slices alias.
        let band = unsafe { std::slice::from_raw_parts_mut(base.at(start), end - start) };
        f(index * per, band);
    });
}

/// Moves `rows` of the columns `x0..x0 + width` down by `dy` rows (up when negative): each row
/// takes the pixels of the row `dy` above it. Rows outside `rows` are only read.
///
/// Bands of rows copy within themselves in parallel. The `|dy|` rows a band reads from its
/// neighbour, which the neighbour overwrites, are first saved in `seam`. Returns `false`, leaving
/// `px` untouched, when the area is too small for helpers or the bands too short for the shift.
pub(crate) fn move_rows(
    px: &mut [u32],
    stride: usize,
    threads: usize,
    (x0, width): (usize, usize),
    rows: Range<usize>,
    dy: i32,
    seam: &mut Vec<u32>,
) -> bool {
    let (shift, count) = (dy.unsigned_abs() as usize, rows.len());
    let tiles = threads.min(width * count / MIN_MOVE_PIXELS).min(MAX_THREADS);
    if shift == 0 || tiles <= 1 {
        return false;
    }
    let band = count.div_ceil(tiles);
    // Each band copies at least one row of its own, and the last band takes no saved rows.
    let last = count.checked_sub((tiles - 1) * band);
    if band <= shift || last.is_none_or(|last| last < shift) {
        return false;
    }
    let seam_len = (tiles - 1) * shift * width;
    let Some(from) = rows.start.checked_add_signed(-(dy as isize)) else {
        return false;
    };
    let end = rows.end.max(from + count);
    if seam_len > MAX_SEAM_PIXELS || (end - 1) * stride + x0 + width > px.len() {
        return false;
    }

    // Where bands `b` and `b + 1` meet, save the rows one of them reads from the other.
    seam.clear();
    for b in 0..tiles - 1 {
        let meet = rows.start + (b + 1) * band;
        let first = if dy < 0 { meet } else { meet - shift };
        for y in first..first + shift {
            seam.extend_from_slice(&px[y * stride + x0..][..width]);
        }
    }
    let (base, seam) = (Base(px.as_mut_ptr()), &seam[..]);
    let saved = |b: usize| &seam[b * shift * width..][..shift * width];
    run(tiles, &|t| {
        let y0 = rows.start + t * band;
        let y1 = (y0 + band).min(rows.end);
        // SAFETY: band `t` writes only rows `y0..y1`. It reads them, rows outside `rows`, which
        // no band writes, and `seam`.
        unsafe {
            if dy < 0 {
                let own = if t + 1 == tiles {
                    y1 - y0
                } else {
                    y1 - y0 - shift
                };
                copy_rows(&base, stride, (x0, width), y0 + shift, y0, own);
                if t + 1 < tiles {
                    write_rows(&base, stride, (x0, width), y0 + own, saved(t));
                }
            } else {
                let own = if t == 0 { y1 - y0 } else { y1 - y0 - shift };
                copy_rows(&base, stride, (x0, width), y1 - own - shift, y1 - own, own);
                if t > 0 {
                    write_rows(&base, stride, (x0, width), y0, saved(t - 1));
                }
            }
        }
    });
    true
}

/// Copies `count` rows of the columns `x0..x0 + width` from row `from` to row `to`.
///
/// # Safety
///
/// Both row ranges must lie in the buffer, and no other thread may access them meanwhile.
unsafe fn copy_rows(
    base: &Base,
    stride: usize,
    (x0, width): (usize, usize),
    from: usize,
    to: usize,
    count: usize,
) {
    let row = |y: usize| y * stride + x0;
    // SAFETY: as the caller guarantees; `copy` allows the ranges to overlap.
    unsafe {
        if x0 == 0 && width == stride {
            std::ptr::copy(base.at(row(from)), base.at(row(to)), count * stride);
        } else if to < from {
            for r in 0..count {
                std::ptr::copy(base.at(row(from + r)), base.at(row(to + r)), width);
            }
        } else {
            for r in (0..count).rev() {
                std::ptr::copy(base.at(row(from + r)), base.at(row(to + r)), width);
            }
        }
    }
}

/// Writes `rows`, each `width` pixels, from row `to` on at column `x0`.
///
/// # Safety
///
/// The rows must lie in the buffer, and no other thread may access them meanwhile.
unsafe fn write_rows(
    base: &Base,
    stride: usize,
    (x0, width): (usize, usize),
    to: usize,
    rows: &[u32],
) {
    for (r, row) in rows.chunks_exact(width).enumerate() {
        // SAFETY: as the caller guarantees; `rows` is a separate buffer.
        unsafe {
            std::ptr::copy_nonoverlapping(row.as_ptr(), base.at((to + r) * stride + x0), width)
        };
    }
}

#[cfg(test)]
mod tests;
