use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use cpui::{Bitmap, Waker};
use image::AnimationDecoder;
use image::codecs::gif::{GifDecoder, GifEncoder};
use image::imageops::FilterType;
use image_webp::WebPDecoder;
use sha2::{Digest, Sha256};
use tokio::sync::{Semaphore, mpsc};

use crate::assets::{kick_badge_svg, rasterize_color_svg};
use crate::model::InlineEmoteScale;

pub const MIN_FRAME_DELAY_MS: u64 = 20;
pub const MAX_FRAME_DELAY_MS: u64 = 2_000;
pub const ANIMATION_COALESCE_WINDOW: Duration = Duration::from_millis(12);
pub const MIN_ANIMATION_REPAINT_INTERVAL: Duration = Duration::from_millis(33);
pub const ANIMATION_VISIBILITY_WINDOW_FRAMES: u64 = 4;
pub const ANIMATION_HIBERNATE_FRAMES: u64 = 90;

/// Animations with up to this many frames (~99% of 7TV/BTTV/FFZ/Twitch emotes) are pre-decoded
/// once on a background worker into an immutable `Arc<[CachedAnimFrame]>` ring with permanent
/// `cpui::Bitmap::key()`s so advancing on the UI thread is O(1) with zero decodes or resizes.
pub const MAX_TIER1_ANIM_FRAMES: usize = 96;

/// Display-bounded animated frame caps for `2x` inline emotes (wide emotes keep width up to
/// 128px while height stays <= 56px).
pub const MAX_CACHED_ANIM_WIDTH: u32 = 128;
pub const MAX_CACHED_ANIM_HEIGHT: u32 = 56;

/// Display-bounded `1x` inline emote decode caps (28-32px standard height, up to 128px wide).
/// True `1x` assets decode at their native dimensions with zero downscaling or oversized buffers,
/// while any oversized fallback asset is bounded to `1x` height instead of `2x`.
pub const MAX_EMOTE_1X_WIDTH: u32 = 128;
pub const MAX_EMOTE_1X_HEIGHT: u32 = 36;
pub const MAX_CACHED_ANIM_1X_WIDTH: u32 = 128;
pub const MAX_CACHED_ANIM_1X_HEIGHT: u32 = 36;

/// High-resolution (`4x`/`3x`) hover tooltip preview bounds & dedicated tiny cache budgets.
pub const MAX_HOVER_EMOTE_WIDTH: u32 = 384;
pub const MAX_HOVER_EMOTE_HEIGHT: u32 = 128;
pub const MAX_HOVER_ANIM_WIDTH: u32 = 256;
pub const MAX_HOVER_ANIM_HEIGHT: u32 = 128;
pub const DEFAULT_MAX_HOVER_ENTRIES: usize = 16;
pub const DEFAULT_MAX_HOVER_BYTES: usize = 6 * 1024 * 1024;
pub const HOVER_CACHE_STALE_FRAMES: u64 = 120;

/// Dedicated bounded cache for `EmotePicker` tiles so browsing large emote tabs never
/// evicts live chat badges or inline chat emotes from the primary LRU.
pub const DEFAULT_MAX_PICKER_ENTRIES: usize = 256;
pub const DEFAULT_MAX_PICKER_BYTES: usize = 16 * 1024 * 1024;
pub const PICKER_CACHE_STALE_FRAMES: u64 = 180;

const TIER2_GIF_BATCH_FRAMES: usize = 24;
const MAX_NEGATIVE_CACHE_ENTRIES: usize = 1_024;
const NEGATIVE_CACHE_TTL: Duration = Duration::from_secs(300);

const MAX_IMAGE_DOWNLOAD_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_MAX_MEMORY_BYTES: usize = 32 * 1024 * 1024;
const DEFAULT_MAX_MEMORY_ENTRIES: usize = 384;
const DEFAULT_MAX_AVATAR_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_MAX_AVATAR_ENTRIES: usize = 384;
const DEFAULT_WORKER_CONCURRENCY: usize = 6;

pub const MAX_EMOTE_WIDTH: u32 = 336;
pub const MAX_EMOTE_HEIGHT: u32 = 112;
pub const MAX_BADGE_DIM: u32 = 48;
pub const MAX_ANIMATED_DIM: u32 = 128;
pub const MAX_PREVIEW_WIDTH: u32 = 488;
pub const MAX_PREVIEW_HEIGHT: u32 = 328;
pub const MAX_FULL_PREVIEW_DIM: u32 = 1600;

/// One pre-decoded animated frame holding a permanent `cpui::Bitmap` (stable `Bitmap::key()`).
#[derive(Clone)]
pub struct CachedAnimFrame {
    pub bitmap: Bitmap,
    pub delay: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSizeLimit {
    Emote1x,
    Emote,
    EmoteHover,
    Badge,
    Preview,
    FullPreview,
}

impl ImageSizeLimit {
    pub const fn from_inline_scale(scale: InlineEmoteScale) -> Self {
        match scale {
            InlineEmoteScale::Scale1x => Self::Emote1x,
            InlineEmoteScale::Scale2x => Self::Emote,
        }
    }

    pub fn max_dimensions(self) -> (u32, u32) {
        match self {
            Self::Emote1x => (MAX_EMOTE_1X_WIDTH, MAX_EMOTE_1X_HEIGHT),
            Self::Emote => (MAX_EMOTE_WIDTH, MAX_EMOTE_HEIGHT),
            Self::EmoteHover => (MAX_HOVER_EMOTE_WIDTH, MAX_HOVER_EMOTE_HEIGHT),
            Self::Badge => (MAX_BADGE_DIM, MAX_BADGE_DIM),
            Self::Preview => (MAX_PREVIEW_WIDTH, MAX_PREVIEW_HEIGHT),
            Self::FullPreview => (MAX_FULL_PREVIEW_DIM, MAX_FULL_PREVIEW_DIM),
        }
    }

    pub fn max_animated_dimensions(self) -> (u32, u32) {
        match self {
            Self::Emote1x => (MAX_CACHED_ANIM_1X_WIDTH, MAX_CACHED_ANIM_1X_HEIGHT),
            Self::Emote | Self::Badge | Self::Preview => {
                (MAX_CACHED_ANIM_WIDTH, MAX_CACHED_ANIM_HEIGHT)
            }
            Self::EmoteHover | Self::FullPreview => (MAX_HOVER_ANIM_WIDTH, MAX_HOVER_ANIM_HEIGHT),
        }
    }

    pub fn svg_target_px(self) -> u32 {
        match self {
            Self::Badge => MAX_BADGE_DIM,
            Self::Emote1x => MAX_EMOTE_1X_HEIGHT,
            Self::Emote => 64,
            Self::EmoteHover => MAX_HOVER_EMOTE_HEIGHT,
            Self::Preview => 256,
            Self::FullPreview => 512,
        }
    }
}

/// Shared coalesced UI waker: ensures at most ONE `cpui::Waker::wake()` call is emitted
/// across all background runtime tasks and image workers until `clear_queued()` runs at the
/// start of `AppRuntime::poll()`.
#[derive(Clone, Default)]
pub struct CoalescedWaker {
    waker: Arc<StdMutex<Option<Waker>>>,
    queued: Arc<AtomicBool>,
}

impl CoalescedWaker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&self, waker: Waker) {
        if let Ok(mut guard) = self.waker.lock() {
            *guard = Some(waker);
        }
    }

    pub fn clone_waker(&self) -> Option<Waker> {
        self.waker.lock().ok().and_then(|g| g.clone())
    }

    pub fn wake(&self) {
        if !self.queued.swap(true, Ordering::AcqRel)
            && let Ok(guard) = self.waker.lock()
            && let Some(w) = guard.as_ref()
        {
            w.wake();
        }
    }

    pub fn clear_queued(&self) {
        self.queued.store(false, Ordering::Release);
    }

    pub fn is_queued(&self) -> bool {
        self.queued.load(Ordering::Acquire)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImagePipelineError {
    #[error("failed to decode image: {0}")]
    Decode(String),
    #[error("network request failed: {0}")]
    Network(String),
    #[error("image exceeds maximum download size")]
    TooLarge,
    #[error("unsupported or invalid image URL")]
    InvalidUrl,
}

enum StreamingWorker {
    Webp {
        bytes: Arc<[u8]>,
        decoder: Box<WebPDecoder<Cursor<Arc<[u8]>>>>,
        raw_buf: Vec<u8>,
        src_width: u32,
        src_height: u32,
        max_w: u32,
        max_h: u32,
        has_alpha: bool,
        num_frames: u32,
        frame_index: u32,
    },
    Gif {
        bytes: Arc<[u8]>,
        next_frame_index: usize,
        max_w: u32,
        max_h: u32,
    },
}

impl StreamingWorker {
    fn approx_bytes(&self) -> usize {
        match self {
            Self::Webp { bytes, raw_buf, .. } => bytes
                .len()
                .saturating_add(raw_buf.capacity())
                .saturating_add(4_096),
            Self::Gif { bytes, .. } => bytes.len().saturating_add(4_096),
        }
    }

    /// Decodes the next frame (or batch of frames for GIF) on a background `spawn_blocking`
    /// worker thread — NEVER invoked on the main UI thread.
    fn decode_next_batch(&mut self) -> Vec<CachedAnimFrame> {
        match self {
            Self::Webp {
                bytes,
                decoder,
                raw_buf,
                src_width,
                src_height,
                max_w,
                max_h,
                has_alpha,
                num_frames,
                frame_index,
            } => {
                if *frame_index >= *num_frames {
                    match WebPDecoder::new(Cursor::new(Arc::clone(bytes))) {
                        Ok(fresh) => {
                            **decoder = fresh;
                            *frame_index = 0;
                        }
                        Err(_) => return Vec::new(),
                    }
                }
                match decoder.read_frame(raw_buf) {
                    Ok(delay_ms) => {
                        *frame_index += 1;
                        let rgba =
                            rgb_or_rgba_to_rgba(raw_buf, *src_width, *src_height, *has_alpha);
                        let (w, h, rgba) =
                            downscale_rgba_bounds(rgba, *src_width, *src_height, *max_w, *max_h);
                        if let Some(bitmap) = Bitmap::from_rgba(w, h, rgba) {
                            return vec![CachedAnimFrame {
                                bitmap,
                                delay: clamp_delay_ms(u64::from(delay_ms)),
                            }];
                        }
                        Vec::new()
                    }
                    Err(_) => {
                        if let Ok(fresh) = WebPDecoder::new(Cursor::new(Arc::clone(bytes))) {
                            **decoder = fresh;
                            *frame_index = 0;
                        }
                        Vec::new()
                    }
                }
            }
            Self::Gif {
                bytes,
                next_frame_index,
                max_w,
                max_h,
            } => {
                let Ok(decoder) = GifDecoder::new(Cursor::new(Arc::clone(bytes))) else {
                    return Vec::new();
                };
                let mut iter = decoder.into_frames();
                let mut skipped = 0usize;
                while skipped < *next_frame_index {
                    if iter.next().is_none() {
                        // Reached EOF -> restart from frame 0.
                        *next_frame_index = 0;
                        let Ok(fresh) = GifDecoder::new(Cursor::new(Arc::clone(bytes))) else {
                            return Vec::new();
                        };
                        iter = fresh.into_frames();
                        break;
                    }
                    skipped += 1;
                }
                let mut batch = Vec::with_capacity(TIER2_GIF_BATCH_FRAMES);
                for _ in 0..TIER2_GIF_BATCH_FRAMES {
                    match iter.next() {
                        Some(Ok(frame)) => {
                            let delay = clamp_delay_ms(gif_frame_delay_ms(&frame));
                            let (src_w, src_h) = frame.buffer().dimensions();
                            let (w, h, rgba) = downscale_rgba_bounds(
                                frame.into_buffer().into_raw(),
                                src_w,
                                src_h,
                                *max_w,
                                *max_h,
                            );
                            if let Some(bitmap) = Bitmap::from_rgba(w, h, rgba) {
                                batch.push(CachedAnimFrame { bitmap, delay });
                            }
                            *next_frame_index += 1;
                        }
                        Some(Err(_)) | None => {
                            *next_frame_index = 0;
                            break;
                        }
                    }
                }
                batch
            }
        }
    }
}

struct PrefetchSlot {
    queue: VecDeque<CachedAnimFrame>,
    inflight: bool,
    worker: Option<Box<StreamingWorker>>,
    approx_worker_bytes: usize,
}

impl PrefetchSlot {
    fn approx_bytes(&self) -> usize {
        let queued: usize = self.queue.iter().map(|f| bitmap_bytes(&f.bitmap)).sum();
        queued.saturating_add(self.approx_worker_bytes)
    }
}

struct Tier2Streaming {
    frame_0: Bitmap,
    total_frames: usize,
    slot: Arc<StdMutex<PrefetchSlot>>,
}

enum AnimatedState {
    /// Tier 1 (`num_frames <= 96`): every frame decoded and downscaled once off-thread into
    /// permanent `Bitmap`s. Advancing is pure O(1) index stepping with zero decodes or allocations.
    PredecodedRing {
        frames: Arc<[CachedAnimFrame]>,
        frame_index: usize,
    },
    /// Tier 2 (`num_frames > 96`): holds the current `Bitmap` while prefetching future frames
    /// asynchronously via a single-in-flight background `spawn_blocking` job.
    Streaming(Box<Tier2Streaming>),
    /// Off-screen for > 90 frames (disk-backed): retains only `frame_0` to free 97%+ RAM,
    /// re-hydrating asynchronously from `disk_cache_path` when drawn again.
    Hibernated { frame_0: Bitmap },
}

enum DecodedAnimInit {
    PredecodedRing {
        frames: Arc<[CachedAnimFrame]>,
        disk_cache_path: Option<PathBuf>,
        size_limit: ImageSizeLimit,
    },
    Streaming {
        frame_0: CachedAnimFrame,
        total_frames: usize,
        initial_queue: VecDeque<CachedAnimFrame>,
        worker: Box<StreamingWorker>,
        disk_cache_path: Option<PathBuf>,
        size_limit: ImageSizeLimit,
    },
}

/// Two-tier animated WebP / GIF image:
/// - Tier 1 (`<= 96` frames): pre-decoded `Arc<[CachedAnimFrame]>` ring with permanent `Bitmap`
///   keys and O(1) zero-allocation main-thread stepping.
/// - Tier 2 (`> 96` frames): asynchronous single-in-flight background frame prefetching with zero
///   synchronous UI-thread decoding.
/// - Off-screen hibernation: drops decoded ring / streaming state after 90 unrendered frames
///   (when disk-backed), keeping only `frame_0` until drawn again.
pub struct StreamingAnimatedImage {
    disk_cache_path: Option<PathBuf>,
    size_limit: ImageSizeLimit,
    width: u32,
    height: u32,
    current: Bitmap,
    next_frame_at: Instant,
    last_drawn_frame: u64,
    frame_decodes: u64,
    state: AnimatedState,
}

impl StreamingAnimatedImage {
    /// Opens an animated WebP or animated GIF from compressed bytes.
    /// Returns `Ok(None)` if the image is a valid single-frame static image (caller should
    /// store it as static). Returns `Err` if bytes cannot be decoded as animated WebP/GIF.
    pub fn open(
        bytes: impl Into<Arc<[u8]>>,
        now: Instant,
    ) -> Result<Option<Self>, ImagePipelineError> {
        Self::open_with_limit(bytes, None, ImageSizeLimit::Emote, now)
    }

    pub fn open_with_disk_path(
        bytes: impl Into<Arc<[u8]>>,
        disk_cache_path: Option<PathBuf>,
        now: Instant,
    ) -> Result<Option<Self>, ImagePipelineError> {
        Self::open_with_limit(bytes, disk_cache_path, ImageSizeLimit::Emote, now)
    }

    pub fn open_with_limit(
        bytes: impl Into<Arc<[u8]>>,
        disk_cache_path: Option<PathBuf>,
        size_limit: ImageSizeLimit,
        now: Instant,
    ) -> Result<Option<Self>, ImagePipelineError> {
        let bytes: Arc<[u8]> = bytes.into();
        let Some(init) = decode_animated_init(bytes, disk_cache_path, size_limit)? else {
            return Ok(None);
        };
        Ok(Some(Self::from_init(init, now)))
    }

    fn from_init(init: DecodedAnimInit, now: Instant) -> Self {
        match init {
            DecodedAnimInit::PredecodedRing {
                frames,
                disk_cache_path,
                size_limit,
            } => {
                let first = &frames[0];
                let (width, height) = first.bitmap.size();
                Self {
                    disk_cache_path,
                    size_limit,
                    width,
                    height,
                    current: first.bitmap.clone(),
                    next_frame_at: now + first.delay,
                    last_drawn_frame: 0,
                    frame_decodes: 1,
                    state: AnimatedState::PredecodedRing {
                        frames,
                        frame_index: 0,
                    },
                }
            }
            DecodedAnimInit::Streaming {
                frame_0,
                total_frames,
                initial_queue,
                worker,
                disk_cache_path,
                size_limit,
            } => {
                let (width, height) = frame_0.bitmap.size();
                let approx_worker_bytes = worker.approx_bytes();
                let slot = Arc::new(StdMutex::new(PrefetchSlot {
                    queue: initial_queue,
                    inflight: false,
                    worker: Some(worker),
                    approx_worker_bytes,
                }));
                Self {
                    disk_cache_path,
                    size_limit,
                    width,
                    height,
                    current: frame_0.bitmap.clone(),
                    next_frame_at: now + frame_0.delay,
                    last_drawn_frame: 0,
                    frame_decodes: 1,
                    state: AnimatedState::Streaming(Box::new(Tier2Streaming {
                        frame_0: frame_0.bitmap,
                        total_frames,
                        slot,
                    })),
                }
            }
        }
    }

    pub fn current_bitmap(&mut self, current_frame_no: u64) -> &Bitmap {
        self.last_drawn_frame = current_frame_no;
        &self.current
    }

    pub fn peek_bitmap(&self) -> &Bitmap {
        &self.current
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn aspect_ratio(&self) -> f32 {
        if self.height == 0 {
            1.0
        } else {
            (self.width as f32 / self.height as f32).clamp(0.1, 10.0)
        }
    }

    pub fn last_drawn_frame(&self) -> u64 {
        self.last_drawn_frame
    }

    /// Number of animation frame steps displayed (1 on initial frame 0, incremented on each step).
    pub fn frame_decodes(&self) -> u64 {
        self.frame_decodes
    }

    /// Number of synchronous frame decodes performed on the main UI thread (always 0).
    pub fn main_thread_decodes(&self) -> u64 {
        0
    }

    /// Whether this animation is backed by a Tier 1 pre-decoded `Arc<[CachedAnimFrame]>` ring.
    pub fn is_predecoded_ring(&self) -> bool {
        matches!(self.state, AnimatedState::PredecodedRing { .. })
    }

    /// Total frames in the animation (1 while hibernated).
    pub fn frame_count(&self) -> usize {
        match &self.state {
            AnimatedState::PredecodedRing { frames, .. } => frames.len(),
            AnimatedState::Streaming(s) => s.total_frames,
            AnimatedState::Hibernated { .. } => 1,
        }
    }

    pub fn is_hibernated(&self) -> bool {
        matches!(self.state, AnimatedState::Hibernated { .. })
    }

    pub fn approx_bytes(&self) -> usize {
        match &self.state {
            AnimatedState::PredecodedRing { frames, .. } => {
                frames.iter().map(|f| bitmap_bytes(&f.bitmap)).sum()
            }
            AnimatedState::Streaming(s) => {
                let base = bitmap_bytes(&self.current).saturating_add(bitmap_bytes(&s.frame_0));
                let slot_bytes = s.slot.try_lock().map_or(0, |guard| guard.approx_bytes());
                base.saturating_add(slot_bytes)
            }
            AnimatedState::Hibernated { frame_0 } => bitmap_bytes(frame_0),
        }
    }

    /// Drops the decoded ring (or Tier 2 streaming worker) when backed by an existing
    /// `disk_cache_path`, retaining only `frame_0: Bitmap` to free 97%+ of RAM.
    /// Returns the number of bytes freed.
    pub fn hibernate(&mut self) -> usize {
        if self.is_hibernated() {
            return 0;
        }
        let Some(path) = &self.disk_cache_path else {
            return 0;
        };
        if !path.exists() {
            return 0;
        }
        let before = self.approx_bytes();
        let frame_0 = match &self.state {
            AnimatedState::PredecodedRing { frames, .. } => frames[0].bitmap.clone(),
            AnimatedState::Streaming(s) => s.frame_0.clone(),
            AnimatedState::Hibernated { frame_0 } => frame_0.clone(),
        };
        let (w, h) = frame_0.size();
        self.width = w;
        self.height = h;
        self.current = frame_0.clone();
        self.state = AnimatedState::Hibernated { frame_0 };
        before.saturating_sub(self.approx_bytes())
    }

    fn apply_wake(&mut self, init: DecodedAnimInit, now: Instant) -> isize {
        let before = self.approx_bytes() as isize;
        match init {
            DecodedAnimInit::PredecodedRing { frames, .. } => {
                let first = &frames[0];
                let (w, h) = first.bitmap.size();
                self.width = w;
                self.height = h;
                self.current = first.bitmap.clone();
                self.next_frame_at = now + first.delay;
                self.frame_decodes += 1;
                self.state = AnimatedState::PredecodedRing {
                    frames,
                    frame_index: 0,
                };
            }
            DecodedAnimInit::Streaming {
                frame_0,
                total_frames,
                initial_queue,
                worker,
                ..
            } => {
                let (w, h) = frame_0.bitmap.size();
                let approx_worker_bytes = worker.approx_bytes();
                let slot = Arc::new(StdMutex::new(PrefetchSlot {
                    queue: initial_queue,
                    inflight: false,
                    worker: Some(worker),
                    approx_worker_bytes,
                }));
                self.width = w;
                self.height = h;
                self.current = frame_0.bitmap.clone();
                self.next_frame_at = now + frame_0.delay;
                self.frame_decodes += 1;
                self.state = AnimatedState::Streaming(Box::new(Tier2Streaming {
                    frame_0: frame_0.bitmap,
                    total_frames,
                    slot,
                }));
            }
        }
        self.approx_bytes() as isize - before
    }

    /// Triggers a single-in-flight background `spawn_blocking` prefetch for Tier 2 streaming
    /// animations without calling `waker.wake()` (the normal 33ms animation timer picks up the
    /// prefetched frame on its due tick).
    pub fn prefetch_next(&self, handle: &tokio::runtime::Handle, sem: &Arc<Semaphore>) {
        let AnimatedState::Streaming(streaming) = &self.state else {
            return;
        };
        let Ok(mut guard) = streaming.slot.try_lock() else {
            return;
        };
        // Keep at least 1 frame queued for WebP, or refill GIF batch when <= 4 frames remain.
        let low_watermark = match guard.worker.as_deref() {
            Some(StreamingWorker::Gif { .. }) => 4,
            Some(StreamingWorker::Webp { .. }) => 1,
            None => return,
        };
        if guard.inflight || guard.queue.len() >= low_watermark {
            return;
        }
        let Some(mut worker) = guard.worker.take() else {
            return;
        };
        guard.inflight = true;
        drop(guard);

        let slot = Arc::clone(&streaming.slot);
        let sem = Arc::clone(sem);
        handle.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => {
                    if let Ok(mut guard) = slot.lock() {
                        guard.worker = Some(worker);
                        guard.inflight = false;
                    }
                    return;
                }
            };
            let decoded = tokio::task::spawn_blocking(move || {
                let frames = worker.decode_next_batch();
                let worker_bytes = worker.approx_bytes();
                (worker, frames, worker_bytes)
            })
            .await;

            if let Ok((worker, frames, worker_bytes)) = decoded
                && let Ok(mut guard) = slot.lock()
            {
                for f in frames {
                    guard.queue.push_back(f);
                }
                guard.approx_worker_bytes = worker_bytes;
                guard.worker = Some(worker);
                guard.inflight = false;
            } else if let Ok(mut guard) = slot.lock() {
                guard.inflight = false;
            }
        });
    }

    pub fn is_recently_drawn(&self, current_frame_no: u64) -> bool {
        self.last_drawn_frame > 0
            && self.last_drawn_frame
                >= current_frame_no.saturating_sub(ANIMATION_VISIBILITY_WINDOW_FRAMES)
    }

    pub fn next_frame_at(&self) -> Instant {
        self.next_frame_at
    }

    /// Advances to the next frame if `now >= next_frame_at` and this image was drawn within the
    /// last 4 frames (`ANIMATION_VISIBILITY_WINDOW_FRAMES`). Loops seamlessly on EOF.
    pub fn advance(&mut self, now: Instant, current_frame_no: u64) -> bool {
        self.advance_with_lookahead(now, current_frame_no, Duration::ZERO)
    }

    /// Advances to the next frame if `next_frame_at <= now + lookahead` and this image was drawn
    /// within the last 4 frames (`ANIMATION_VISIBILITY_WINDOW_FRAMES`).
    /// Never performs synchronous image decoding or resizing on the UI thread.
    pub fn advance_with_lookahead(
        &mut self,
        now: Instant,
        current_frame_no: u64,
        lookahead: Duration,
    ) -> bool {
        let cutoff = now.checked_add(lookahead).unwrap_or(now);
        if self.is_hibernated()
            || !self.is_recently_drawn(current_frame_no)
            || cutoff < self.next_frame_at
        {
            return false;
        }
        match &mut self.state {
            AnimatedState::Hibernated { .. } => false,
            AnimatedState::PredecodedRing {
                frames,
                frame_index,
            } => {
                if frames.is_empty() {
                    return false;
                }
                *frame_index = (*frame_index + 1) % frames.len();
                let next = &frames[*frame_index];
                let (w, h) = next.bitmap.size();
                self.width = w;
                self.height = h;
                self.current = next.bitmap.clone();
                self.next_frame_at = now + next.delay;
                self.frame_decodes += 1;
                true
            }
            AnimatedState::Streaming(streaming) => {
                let next_frame = streaming
                    .slot
                    .try_lock()
                    .ok()
                    .and_then(|mut guard| guard.queue.pop_front());
                if let Some(next) = next_frame {
                    let (w, h) = next.bitmap.size();
                    self.width = w;
                    self.height = h;
                    self.current = next.bitmap;
                    self.next_frame_at = now + next.delay;
                    self.frame_decodes += 1;
                    true
                } else {
                    // Background decode still in flight: hold current frame without blocking UI.
                    self.next_frame_at = now + Duration::from_millis(MIN_FRAME_DELAY_MS);
                    false
                }
            }
        }
    }
}

fn decode_animated_init(
    bytes: Arc<[u8]>,
    disk_cache_path: Option<PathBuf>,
    size_limit: ImageSizeLimit,
) -> Result<Option<DecodedAnimInit>, ImagePipelineError> {
    if is_webp(&bytes) {
        return decode_animated_webp_init(bytes, disk_cache_path, size_limit);
    }
    if is_gif(&bytes) {
        return decode_animated_gif_init(bytes, disk_cache_path, size_limit);
    }
    Ok(None)
}

fn decode_animated_webp_init(
    bytes: Arc<[u8]>,
    disk_cache_path: Option<PathBuf>,
    size_limit: ImageSizeLimit,
) -> Result<Option<DecodedAnimInit>, ImagePipelineError> {
    let mut decoder = WebPDecoder::new(Cursor::new(Arc::clone(&bytes)))
        .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
    let num_frames = decoder.num_frames();
    if !decoder.is_animated() || num_frames <= 1 {
        return Ok(None);
    }
    let (src_width, src_height) = decoder.dimensions();
    let (max_w, max_h) = size_limit.max_animated_dimensions();
    let has_alpha = decoder.has_alpha();
    let buf_size = decoder
        .output_buffer_size()
        .ok_or_else(|| ImagePipelineError::Decode("webp dimensions overflow".to_string()))?;
    let mut raw_buf = vec![0u8; buf_size];

    if (num_frames as usize) <= MAX_TIER1_ANIM_FRAMES {
        // Tier 1: decode and downscale every frame once off-thread, then drop decoder & bytes.
        let mut frames = Vec::with_capacity(num_frames as usize);
        for _ in 0..num_frames {
            let delay_ms = match decoder.read_frame(&mut raw_buf) {
                Ok(ms) => ms,
                Err(_) if !frames.is_empty() => break,
                Err(e) => return Err(ImagePipelineError::Decode(e.to_string())),
            };
            let rgba = rgb_or_rgba_to_rgba(&raw_buf, src_width, src_height, has_alpha);
            let (w, h, rgba) = downscale_rgba_bounds(rgba, src_width, src_height, max_w, max_h);
            let bitmap = Bitmap::from_rgba(w, h, rgba).ok_or_else(|| {
                ImagePipelineError::Decode("invalid webp frame buffer".to_string())
            })?;
            frames.push(CachedAnimFrame {
                bitmap,
                delay: clamp_delay_ms(u64::from(delay_ms)),
            });
        }
        if frames.len() <= 1 {
            return Ok(None);
        }
        return Ok(Some(DecodedAnimInit::PredecodedRing {
            frames: Arc::from(frames),
            disk_cache_path,
            size_limit,
        }));
    }

    // Tier 2 (> 96 frames): decode frame 0 + prefetch frame 1, keep worker for async prefetch.
    let delay0_ms = decoder
        .read_frame(&mut raw_buf)
        .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
    let rgba0 = rgb_or_rgba_to_rgba(&raw_buf, src_width, src_height, has_alpha);
    let (w0, h0, rgba0) = downscale_rgba_bounds(rgba0, src_width, src_height, max_w, max_h);
    let bmp0 = Bitmap::from_rgba(w0, h0, rgba0)
        .ok_or_else(|| ImagePipelineError::Decode("invalid webp frame buffer".to_string()))?;
    let frame_0 = CachedAnimFrame {
        bitmap: bmp0,
        delay: clamp_delay_ms(u64::from(delay0_ms)),
    };

    let mut initial_queue = VecDeque::with_capacity(1);
    let mut frame_index = 1u32;
    if let Ok(delay1_ms) = decoder.read_frame(&mut raw_buf) {
        let rgba1 = rgb_or_rgba_to_rgba(&raw_buf, src_width, src_height, has_alpha);
        let (w1, h1, rgba1) = downscale_rgba_bounds(rgba1, src_width, src_height, max_w, max_h);
        if let Some(bmp1) = Bitmap::from_rgba(w1, h1, rgba1) {
            initial_queue.push_back(CachedAnimFrame {
                bitmap: bmp1,
                delay: clamp_delay_ms(u64::from(delay1_ms)),
            });
            frame_index = 2;
        }
    }

    let worker = Box::new(StreamingWorker::Webp {
        bytes,
        decoder: Box::new(decoder),
        raw_buf,
        src_width,
        src_height,
        max_w,
        max_h,
        has_alpha,
        num_frames,
        frame_index,
    });
    Ok(Some(DecodedAnimInit::Streaming {
        frame_0,
        total_frames: num_frames as usize,
        initial_queue,
        worker,
        disk_cache_path,
        size_limit,
    }))
}

fn decode_animated_gif_init(
    bytes: Arc<[u8]>,
    disk_cache_path: Option<PathBuf>,
    size_limit: ImageSizeLimit,
) -> Result<Option<DecodedAnimInit>, ImagePipelineError> {
    let decoder = GifDecoder::new(Cursor::new(Arc::clone(&bytes)))
        .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
    let (max_w, max_h) = size_limit.max_animated_dimensions();
    let mut iter = decoder.into_frames();
    let mut frames = Vec::new();
    let mut exceeded_tier1 = false;

    for next in iter.by_ref() {
        let frame = match next {
            Ok(f) => f,
            Err(_) if frames.len() >= 2 => break,
            Err(e) => return Err(ImagePipelineError::Decode(e.to_string())),
        };
        if frames.len() >= MAX_TIER1_ANIM_FRAMES {
            exceeded_tier1 = true;
            break;
        }
        let delay = clamp_delay_ms(gif_frame_delay_ms(&frame));
        let (src_w, src_h) = frame.buffer().dimensions();
        let (w, h, rgba) =
            downscale_rgba_bounds(frame.into_buffer().into_raw(), src_w, src_h, max_w, max_h);
        let bitmap = Bitmap::from_rgba(w, h, rgba)
            .ok_or_else(|| ImagePipelineError::Decode("invalid gif frame buffer".to_string()))?;
        frames.push(CachedAnimFrame { bitmap, delay });
    }

    if frames.len() <= 1 {
        return Ok(None);
    }

    if !exceeded_tier1 {
        return Ok(Some(DecodedAnimInit::PredecodedRing {
            frames: Arc::from(frames),
            disk_cache_path,
            size_limit,
        }));
    }

    // Tier 2 (> 96 frames): retain frame 0 + initial batch of `TIER2_GIF_BATCH_FRAMES`,
    // count remaining frames for metadata, and stream future batches off-thread.
    let mut total_frames = frames.len() + 1; // +1 for the frame that triggered `exceeded_tier1`
    while iter.next().is_some() {
        total_frames += 1;
    }
    let mut drained = frames.into_iter();
    let frame_0 = drained
        .next()
        .ok_or_else(|| ImagePipelineError::Decode("empty gif".to_string()))?;
    let initial_queue: VecDeque<CachedAnimFrame> = drained.take(TIER2_GIF_BATCH_FRAMES).collect();
    let next_frame_index = 1 + initial_queue.len();
    let worker = Box::new(StreamingWorker::Gif {
        bytes,
        next_frame_index,
        max_w,
        max_h,
    });
    Ok(Some(DecodedAnimInit::Streaming {
        frame_0,
        total_frames,
        initial_queue,
        worker,
        disk_cache_path,
        size_limit,
    }))
}

fn bitmap_bytes(bmp: &Bitmap) -> usize {
    let (w, h) = bmp.size();
    (w as usize).saturating_mul(h as usize).saturating_mul(4)
}

fn clamp_delay_ms(ms: u64) -> Duration {
    Duration::from_millis(ms.clamp(MIN_FRAME_DELAY_MS, MAX_FRAME_DELAY_MS))
}

fn gif_frame_delay_ms(frame: &image::Frame) -> u64 {
    let (num, den) = frame.delay().numer_denom_ms();
    u64::from(num.checked_div(den).unwrap_or(num))
}

fn rgb_or_rgba_to_rgba(buf: &[u8], width: u32, height: u32, has_alpha: bool) -> Vec<u8> {
    if has_alpha {
        buf.to_vec()
    } else {
        let mut out = Vec::with_capacity(width as usize * height as usize * 4);
        for chunk in buf.as_chunks::<3>().0 {
            out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
        }
        out
    }
}

fn downscale_rgba_bounds(
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    max_w: u32,
    max_h: u32,
) -> (u32, u32, Vec<u8>) {
    if width <= max_w && height <= max_h {
        return (width, height, rgba);
    }
    let Some(img) = image::RgbaImage::from_raw(width, height, rgba) else {
        return (width, height, Vec::new());
    };
    let scale = (max_w as f32 / width as f32).min(max_h as f32 / height as f32);
    let new_w = ((width as f32 * scale).round() as u32).clamp(1, max_w);
    let new_h = ((height as f32 * scale).round() as u32).clamp(1, max_h);
    let resized = image::imageops::resize(&img, new_w, new_h, FilterType::Triangle);
    (new_w, new_h, resized.into_raw())
}

fn is_webp(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

fn is_gif(bytes: &[u8]) -> bool {
    bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a")
}

fn is_svg(bytes: &[u8]) -> bool {
    let trimmed = bytes
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(256)
        .collect::<Vec<u8>>();
    let Ok(prefix) = std::str::from_utf8(&trimmed) else {
        return false;
    };
    let lower = prefix.to_ascii_lowercase();
    lower.starts_with("<svg") || (lower.starts_with("<?xml") && lower.contains("<svg"))
}

fn downscale_bitmap_if_needed(
    bmp: Bitmap,
    max_w: u32,
    max_h: u32,
) -> Result<(Bitmap, f32), ImagePipelineError> {
    let (w, h) = bmp.size();
    let aspect = if h == 0 {
        1.0
    } else {
        (w as f32 / h as f32).clamp(0.1, 10.0)
    };
    if w <= max_w && h <= max_h {
        return Ok((bmp, aspect));
    }
    let Some(img) = image::RgbaImage::from_raw(w, h, bmp.rgba().to_vec()) else {
        return Ok((bmp, aspect));
    };
    let scale = (max_w as f32 / w as f32).min(max_h as f32 / h as f32);
    let new_w = ((w as f32 * scale).round() as u32).clamp(1, max_w);
    let new_h = ((h as f32 * scale).round() as u32).clamp(1, max_h);
    let resized = image::imageops::resize(&img, new_w, new_h, FilterType::Triangle);
    let out = Bitmap::from_rgba(new_w, new_h, resized.into_raw())
        .ok_or_else(|| ImagePipelineError::Decode("invalid resized rgba buffer".to_string()))?;
    Ok((out, aspect))
}

fn downscale_dynamic_image_if_needed(
    dyn_img: image::DynamicImage,
    max_w: u32,
    max_h: u32,
) -> Result<(Bitmap, f32), ImagePipelineError> {
    let (w, h) = (dyn_img.width(), dyn_img.height());
    let aspect = if h == 0 {
        1.0
    } else {
        (w as f32 / h as f32).clamp(0.1, 10.0)
    };
    let rgba = if w > max_w || h > max_h {
        dyn_img
            .resize(max_w, max_h, FilterType::Triangle)
            .to_rgba8()
    } else {
        dyn_img.to_rgba8()
    };
    let (rw, rh) = rgba.dimensions();
    let bmp = Bitmap::from_rgba(rw, rh, rgba.into_raw())
        .ok_or_else(|| ImagePipelineError::Decode("invalid rgba size".to_string()))?;
    Ok((bmp, aspect))
}

/// Applies an antialiased circular alpha mask to an RGBA image, downscaling cleanly to
/// `diameter_px x diameter_px` once on load so `ui.image(bmp).size(d, d)` has 100% cache reuse.
pub fn make_circular_avatar_bitmap(
    source_bytes: &[u8],
    diameter_px: u32,
) -> Result<Bitmap, ImagePipelineError> {
    let d = diameter_px.clamp(8, 512);
    let rgba = if is_svg(source_bytes) {
        let text = std::str::from_utf8(source_bytes)
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let bmp = rasterize_color_svg(text, d, d)
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        bmp.rgba().to_vec()
    } else {
        let dyn_img = image::load_from_memory(source_bytes)
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let resized = dyn_img.resize_to_fill(d, d, FilterType::Triangle);
        resized.to_rgba8().into_raw()
    };

    let masked = apply_circular_mask(rgba, d);
    Bitmap::from_rgba(d, d, masked)
        .ok_or_else(|| ImagePipelineError::Decode("failed to build circular avatar".to_string()))
}

pub fn apply_circular_mask(mut rgba: Vec<u8>, diameter_px: u32) -> Vec<u8> {
    let d = diameter_px as usize;
    let center = diameter_px as f32 * 0.5;
    let radius = center;
    for y in 0..d {
        let dy = y as f32 + 0.5 - center;
        for x in 0..d {
            let dx = x as f32 + 0.5 - center;
            let dist = dx.hypot(dy);
            let idx = (y * d + x) * 4 + 3;
            if idx >= rgba.len() {
                continue;
            }
            if dist >= radius + 0.5 {
                rgba[idx] = 0;
            } else if dist > radius - 0.5 {
                let coverage = (radius + 0.5 - dist).clamp(0.0, 1.0);
                rgba[idx] = ((f32::from(rgba[idx]) * coverage).round()).clamp(0.0, 255.0) as u8;
            }
        }
    }
    rgba
}

/// Decodes raw image bytes (PNG, JPEG, WebP, GIF, SVG) into either a `StreamingAnimatedImage`
/// or a static `Bitmap` with its aspect ratio.
pub fn decode_image_bytes(
    bytes: Vec<u8>,
    now: Instant,
    svg_target_px: u32,
) -> Result<DecodedImage, ImagePipelineError> {
    decode_image_bytes_for_limit(bytes, now, svg_target_px, ImageSizeLimit::Preview)
}

/// Decodes raw image bytes using the exact static and animated bounds for `limit`.
pub fn decode_image_bytes_with_limit(
    bytes: Vec<u8>,
    now: Instant,
    limit: ImageSizeLimit,
) -> Result<DecodedImage, ImagePipelineError> {
    decode_image_bytes_for_limit(bytes, now, limit.svg_target_px(), limit)
}

fn decode_image_bytes_for_limit(
    bytes: Vec<u8>,
    now: Instant,
    svg_target_px: u32,
    limit: ImageSizeLimit,
) -> Result<DecodedImage, ImagePipelineError> {
    let (max_w, max_h) = limit.max_dimensions();
    if is_svg(&bytes) {
        let text =
            std::str::from_utf8(&bytes).map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let px = svg_target_px.clamp(16, 256);
        let bmp = rasterize_color_svg(text, px, px)
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        return Ok(DecodedImage::Static {
            bitmap: bmp,
            aspect_ratio: 1.0,
        });
    }

    if is_webp(&bytes) || is_gif(&bytes) {
        let shared: Arc<[u8]> = Arc::from(bytes);
        if let Ok(Some(anim)) =
            StreamingAnimatedImage::open_with_limit(Arc::clone(&shared), None, limit, now)
        {
            return Ok(DecodedImage::Animated(Box::new(anim)));
        }
        // Single-frame WebP or GIF fallback to static decode + downscale cap.
        if is_webp(&shared)
            && let Ok(bmp) = Bitmap::from_webp(&shared)
        {
            let (bitmap, aspect_ratio) = downscale_bitmap_if_needed(bmp, max_w, max_h)?;
            return Ok(DecodedImage::Static {
                bitmap,
                aspect_ratio,
            });
        }
        let dyn_img = image::load_from_memory(&shared)
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let (bitmap, aspect_ratio) = downscale_dynamic_image_if_needed(dyn_img, max_w, max_h)?;
        return Ok(DecodedImage::Static {
            bitmap,
            aspect_ratio,
        });
    }

    // Fast path for PNG & JPEG via cpui built-ins, falling back to `image` crate, with downscale cap.
    if let Ok(bmp) = Bitmap::from_png(&bytes) {
        let (bitmap, aspect_ratio) = downscale_bitmap_if_needed(bmp, max_w, max_h)?;
        return Ok(DecodedImage::Static {
            bitmap,
            aspect_ratio,
        });
    }
    if let Ok(bmp) = Bitmap::from_jpeg(&bytes) {
        let (bitmap, aspect_ratio) = downscale_bitmap_if_needed(bmp, max_w, max_h)?;
        return Ok(DecodedImage::Static {
            bitmap,
            aspect_ratio,
        });
    }
    let dyn_img =
        image::load_from_memory(&bytes).map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
    let (bitmap, aspect_ratio) = downscale_dynamic_image_if_needed(dyn_img, max_w, max_h)?;
    Ok(DecodedImage::Static {
        bitmap,
        aspect_ratio,
    })
}

pub enum DecodedImage {
    Static { bitmap: Bitmap, aspect_ratio: f32 },
    Animated(Box<StreamingAnimatedImage>),
}

enum ImageJobOutput {
    Static { bitmap: Bitmap, aspect_ratio: f32 },
    Animated(Box<DecodedAnimInit>),
}

enum CompletedJob {
    Image {
        url: String,
        limit: ImageSizeLimit,
        result: Result<ImageJobOutput, String>,
    },
    HoverPreview {
        url: String,
        limit: ImageSizeLimit,
        result: Result<ImageJobOutput, String>,
    },
    PickerEmote {
        url: String,
        limit: ImageSizeLimit,
        result: Result<ImageJobOutput, String>,
    },
    AnimatedWake {
        url: String,
        result: Result<ImageJobOutput, String>,
    },
    Avatar {
        url: String,
        diameter_px: u32,
        result: Result<Bitmap, String>,
    },
}

enum CachedEntry {
    Static {
        bitmap: Bitmap,
        aspect_ratio: f32,
        last_drawn_frame: u64,
        last_used_seq: u64,
        size_limit: ImageSizeLimit,
    },
    Animated {
        anim: Box<StreamingAnimatedImage>,
        last_used_seq: u64,
    },
}

impl CachedEntry {
    fn approx_bytes(&self) -> usize {
        match self {
            Self::Static { bitmap, .. } => bitmap_bytes(bitmap),
            Self::Animated { anim, .. } => anim.approx_bytes(),
        }
    }

    fn last_drawn_frame(&self) -> u64 {
        match self {
            Self::Static {
                last_drawn_frame, ..
            } => *last_drawn_frame,
            Self::Animated { anim, .. } => anim.last_drawn_frame(),
        }
    }

    fn last_used_seq(&self) -> u64 {
        match self {
            Self::Static { last_used_seq, .. } | Self::Animated { last_used_seq, .. } => {
                *last_used_seq
            }
        }
    }

    fn satisfies_limit(&self, limit: ImageSizeLimit, allow_upgrade: bool) -> bool {
        match self {
            Self::Static { size_limit, .. } => {
                let (sw, sh) = size_limit.max_dimensions();
                let (rw, rh) = limit.max_dimensions();
                !(rw > sw || rh > sh) || !allow_upgrade
            }
            Self::Animated { .. } => true,
        }
    }

    fn touch_and_read(
        &mut self,
        current_frame_no: u64,
        seq: u64,
    ) -> ((Bitmap, f32), Option<(PathBuf, ImageSizeLimit)>) {
        match self {
            Self::Static {
                bitmap,
                aspect_ratio,
                last_drawn_frame,
                last_used_seq,
                ..
            } => {
                *last_drawn_frame = current_frame_no;
                *last_used_seq = seq;
                ((bitmap.clone(), *aspect_ratio), None)
            }
            Self::Animated {
                anim,
                last_used_seq,
            } => {
                *last_used_seq = seq;
                let aspect = anim.aspect_ratio();
                let bmp = anim.current_bitmap(current_frame_no).clone();
                let wake = anim
                    .is_hibernated()
                    .then(|| anim.disk_cache_path.clone().map(|p| (p, anim.size_limit)))
                    .flatten();
                ((bmp, aspect), wake)
            }
        }
    }
}

struct AvatarEntry {
    bitmap: Bitmap,
    last_drawn_frame: u64,
    last_used_seq: u64,
}

impl AvatarEntry {
    fn approx_bytes(&self) -> usize {
        bitmap_bytes(&self.bitmap)
    }
}

/// High-performance async image cache with:
/// - Bounded HTTP + `spawn_blocking` off-thread decode worker pool (ZERO main-thread decoding!)
/// - Two-tier animated emotes: pre-decoded `Arc<[CachedAnimFrame]>` ring (`<= 96` frames) with
///   permanent `Bitmap::key()`s + async background streaming prefetch (`> 96` frames)
/// - Downscaling of oversized static & animated bitmaps to display bounds on worker threads
/// - SHA-256 keyed on-disk cache (`config.image_cache_dir`)
/// - Strict byte-budgeted + count-bounded O(1)-touch LRU for emotes/badges (32 MiB / 384 entries)
///   AND zero-alloc hit pre-masked circular avatars (8 MiB / 384 entries)
/// - Bounded negative cache (1,024 URLs, 5 min TTL) that never wakes the UI on failed fetches
/// - 4-frame visibility gating and 90-frame off-screen hibernation with zero-flicker re-hydration
pub struct ImageCache {
    cache_dir: PathBuf,
    client: reqwest::Client,
    semaphore: Arc<Semaphore>,
    tx: mpsc::UnboundedSender<CompletedJob>,
    rx: mpsc::UnboundedReceiver<CompletedJob>,
    entries: HashMap<String, CachedEntry>,
    inflight_images: HashSet<String>,
    inflight_wakes: HashSet<String>,
    max_entries: usize,
    max_memory_bytes: usize,
    current_memory_bytes: usize,
    /// Small dedicated bounded cache for lazy-loaded `4x`/`3x` emote hover previews, completely
    /// isolated from the main inline emote LRU and evicted quickly once hovering ends.
    hover_entries: HashMap<String, CachedEntry>,
    inflight_hovers: HashSet<String>,
    max_hover_entries: usize,
    max_hover_bytes: usize,
    current_hover_bytes: usize,
    /// Dedicated bounded cache for `EmotePicker` tiles so browsing large emote tabs never
    /// evicts live chat badges or inline chat emotes from `entries`.
    picker_entries: HashMap<String, CachedEntry>,
    inflight_picker: HashSet<String>,
    max_picker_entries: usize,
    max_picker_bytes: usize,
    current_picker_bytes: usize,
    /// Two-level map (`diameter_px -> url -> AvatarEntry`) for zero-alloc `&str` lookups on hit.
    avatars: HashMap<u32, HashMap<String, AvatarEntry>>,
    avatar_count: usize,
    inflight_avatars: HashMap<u32, HashSet<String>>,
    max_avatar_entries: usize,
    max_avatar_bytes: usize,
    current_avatar_bytes: usize,
    /// Bounded negative cache (`url -> failed_at`, max 1,024 entries, 5 min TTL) preventing
    /// repeated re-fetches of 404/broken URLs even after LRU churn.
    failed_urls: HashMap<String, Instant>,
    use_seq: u64,
    current_frame_no: u64,
    last_runtime: Option<tokio::runtime::Handle>,
    waker: CoalescedWaker,
}

impl ImageCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self::with_budgets(
            cache_dir,
            DEFAULT_MAX_MEMORY_ENTRIES,
            DEFAULT_MAX_MEMORY_BYTES,
            DEFAULT_MAX_AVATAR_ENTRIES,
            DEFAULT_MAX_AVATAR_BYTES,
            DEFAULT_WORKER_CONCURRENCY,
        )
    }

    pub fn with_options(
        cache_dir: PathBuf,
        max_entries: usize,
        max_avatar_entries: usize,
        worker_concurrency: usize,
    ) -> Self {
        Self::with_budgets(
            cache_dir,
            max_entries,
            DEFAULT_MAX_MEMORY_BYTES,
            max_avatar_entries,
            DEFAULT_MAX_AVATAR_BYTES,
            worker_concurrency,
        )
    }

    pub fn with_budgets(
        cache_dir: PathBuf,
        max_entries: usize,
        max_memory_bytes: usize,
        max_avatar_entries: usize,
        max_avatar_bytes: usize,
        worker_concurrency: usize,
    ) -> Self {
        let _ = std::fs::create_dir_all(&cache_dir);
        let client = crate::net::http::shared_http_client();
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            cache_dir,
            client,
            semaphore: Arc::new(Semaphore::new(worker_concurrency.max(1))),
            tx,
            rx,
            entries: HashMap::new(),
            inflight_images: HashSet::new(),
            inflight_wakes: HashSet::new(),
            max_entries: max_entries.max(8),
            max_memory_bytes: max_memory_bytes.max(64 * 1024),
            current_memory_bytes: 0,
            hover_entries: HashMap::new(),
            inflight_hovers: HashSet::new(),
            max_hover_entries: DEFAULT_MAX_HOVER_ENTRIES,
            max_hover_bytes: DEFAULT_MAX_HOVER_BYTES,
            current_hover_bytes: 0,
            picker_entries: HashMap::new(),
            inflight_picker: HashSet::new(),
            max_picker_entries: DEFAULT_MAX_PICKER_ENTRIES,
            max_picker_bytes: DEFAULT_MAX_PICKER_BYTES,
            current_picker_bytes: 0,
            avatars: HashMap::new(),
            avatar_count: 0,
            inflight_avatars: HashMap::new(),
            max_avatar_entries: max_avatar_entries.max(8),
            max_avatar_bytes: max_avatar_bytes.max(64 * 1024),
            current_avatar_bytes: 0,
            failed_urls: HashMap::new(),
            use_seq: 0,
            current_frame_no: 0,
            last_runtime: None,
            waker: CoalescedWaker::new(),
        }
    }

    pub fn with_hover_budgets(mut self, max_hover_entries: usize, max_hover_bytes: usize) -> Self {
        self.max_hover_entries = max_hover_entries.max(1);
        self.max_hover_bytes = max_hover_bytes.max(64 * 1024);
        self
    }

    pub fn with_picker_budgets(
        mut self,
        max_picker_entries: usize,
        max_picker_bytes: usize,
    ) -> Self {
        self.max_picker_entries = max_picker_entries.max(8);
        self.max_picker_bytes = max_picker_bytes.max(64 * 1024);
        self
    }

    pub fn set_frame_no(&mut self, frame_no: u64) {
        self.current_frame_no = frame_no;
    }

    pub fn set_waker(&self, waker: Waker) {
        self.waker.set(waker);
    }

    pub fn set_coalesced_waker(&mut self, waker: CoalescedWaker) {
        self.waker = waker;
    }

    pub fn cache_path_for_url(&self, url: &str) -> PathBuf {
        disk_cache_path(&self.cache_dir, url)
    }

    pub fn is_url_negatively_cached(&self, url: &str) -> bool {
        self.failed_urls
            .get(url)
            .is_some_and(|at| Instant::now().saturating_duration_since(*at) < NEGATIVE_CACHE_TTL)
    }

    pub fn negative_cache_len(&self) -> usize {
        self.failed_urls.len()
    }

    fn next_seq(&mut self) -> u64 {
        self.use_seq = self.use_seq.wrapping_add(1);
        self.use_seq
    }

    fn record_failed_url(&mut self, url: String, now: Instant) {
        if self.failed_urls.len() >= MAX_NEGATIVE_CACHE_ENTRIES
            && !self.failed_urls.contains_key(&url)
        {
            self.failed_urls
                .retain(|_, ts| now.saturating_duration_since(*ts) < NEGATIVE_CACHE_TTL);
            if self.failed_urls.len() >= MAX_NEGATIVE_CACHE_ENTRIES
                && let Some(oldest_key) = self
                    .failed_urls
                    .iter()
                    .min_by_key(|(_, ts)| **ts)
                    .map(|(k, _)| k.clone())
            {
                self.failed_urls.remove(&oldest_key);
            }
        }
        self.failed_urls.insert(url, now);
    }

    fn check_negative_cache(&mut self, url: &str, now: Instant) -> bool {
        if let Some(&failed_at) = self.failed_urls.get(url) {
            if now.saturating_duration_since(failed_at) < NEGATIVE_CACHE_TTL {
                return true;
            }
            self.failed_urls.remove(url);
        }
        false
    }

    /// Inserts already-decoded bytes directly into the cache (useful for embedded assets or tests).
    pub fn insert_bytes(
        &mut self,
        url: impl Into<String>,
        bytes: Vec<u8>,
        now: Instant,
    ) -> Result<(), ImagePipelineError> {
        let decoded = decode_image_bytes(bytes, now, 48)?;
        self.insert_decoded_inline(url.into(), decoded, ImageSizeLimit::Badge);
        Ok(())
    }

    /// Inserts bytes decoded using the exact static/animated bounds for `limit`.
    pub fn insert_bytes_with_limit(
        &mut self,
        url: impl Into<String>,
        bytes: Vec<u8>,
        limit: ImageSizeLimit,
        now: Instant,
    ) -> Result<(), ImagePipelineError> {
        let decoded = decode_image_bytes_with_limit(bytes, now, limit)?;
        self.insert_decoded_inline(url.into(), decoded, limit);
        Ok(())
    }

    /// Inserts bytes directly into the dedicated hover tooltip preview cache (`ImageSizeLimit::EmoteHover`).
    pub fn insert_hover_bytes(
        &mut self,
        url: impl Into<String>,
        bytes: Vec<u8>,
        now: Instant,
    ) -> Result<(), ImagePipelineError> {
        let decoded = decode_image_bytes_with_limit(bytes, now, ImageSizeLimit::EmoteHover)?;
        let key = url.into();
        self.failed_urls.remove(&key);
        let entry = self.make_cached_entry(decoded, ImageSizeLimit::EmoteHover);
        self.insert_hover_entry(key, entry);
        Ok(())
    }

    fn make_cached_entry(
        &mut self,
        decoded: DecodedImage,
        size_limit: ImageSizeLimit,
    ) -> CachedEntry {
        let frame_no = self.current_frame_no;
        let seq = self.next_seq();
        match decoded {
            DecodedImage::Static {
                bitmap,
                aspect_ratio,
            } => CachedEntry::Static {
                bitmap,
                aspect_ratio,
                last_drawn_frame: frame_no,
                last_used_seq: seq,
                size_limit,
            },
            DecodedImage::Animated(mut anim) => {
                anim.last_drawn_frame = frame_no;
                CachedEntry::Animated {
                    anim,
                    last_used_seq: seq,
                }
            }
        }
    }

    fn insert_decoded_inline(
        &mut self,
        key: String,
        decoded: DecodedImage,
        size_limit: ImageSizeLimit,
    ) {
        self.failed_urls.remove(&key);
        let entry = self.make_cached_entry(decoded, size_limit);
        self.insert_entry(key, entry);
    }

    /// Inserts disk-backed bytes (writing to `disk_cache_path` first so off-screen hibernation
    /// can release decoded frames from RAM and re-hydrate on demand).
    pub fn insert_disk_backed_bytes(
        &mut self,
        url: impl Into<String>,
        bytes: Vec<u8>,
        now: Instant,
    ) -> Result<(), ImagePipelineError> {
        let key = url.into();
        let path = self.cache_path_for_url(&key);
        let _ = std::fs::write(&path, &bytes);
        if is_webp(&bytes) || is_gif(&bytes) {
            let shared: Arc<[u8]> = Arc::from(bytes.clone());
            if let Ok(Some(anim)) =
                StreamingAnimatedImage::open_with_disk_path(shared, Some(path), now)
            {
                self.failed_urls.remove(&key);
                let seq = self.next_seq();
                self.insert_entry(
                    key,
                    CachedEntry::Animated {
                        anim: Box::new(anim),
                        last_used_seq: seq,
                    },
                );
                return Ok(());
            }
        }
        self.insert_bytes(key, bytes, now)
    }

    /// Drains all completed background download/decode results into the byte-budgeted LRU.
    /// Zero image decoding happens on the UI thread!
    pub fn poll_completed(&mut self) -> usize {
        let mut count = 0;
        let now = Instant::now();
        while let Ok(job) = self.rx.try_recv() {
            match job {
                CompletedJob::Image { url, limit, result } => {
                    self.inflight_images.remove(&url);
                    let frame_no = self.current_frame_no;
                    match result {
                        Ok(ImageJobOutput::Static {
                            bitmap,
                            aspect_ratio,
                        }) => {
                            self.failed_urls.remove(&url);
                            let dominated = matches!(self.entries.get(&url), Some(CachedEntry::Static { size_limit: existing, .. }) if {
                                let (ew, eh) = existing.max_dimensions();
                                let (nw, nh) = limit.max_dimensions();
                                ew >= nw && eh >= nh
                            });
                            if !dominated {
                                let seq = self.next_seq();
                                self.insert_entry(
                                    url,
                                    CachedEntry::Static {
                                        bitmap,
                                        aspect_ratio,
                                        last_drawn_frame: frame_no,
                                        last_used_seq: seq,
                                        size_limit: limit,
                                    },
                                );
                            }
                            count += 1;
                        }
                        Ok(ImageJobOutput::Animated(init)) => {
                            self.failed_urls.remove(&url);
                            let mut anim = StreamingAnimatedImage::from_init(*init, now);
                            anim.last_drawn_frame = frame_no;
                            let seq = self.next_seq();
                            self.insert_entry(
                                url,
                                CachedEntry::Animated {
                                    anim: Box::new(anim),
                                    last_used_seq: seq,
                                },
                            );
                            count += 1;
                        }
                        Err(_) => {
                            self.record_failed_url(url, now);
                        }
                    }
                }
                CompletedJob::HoverPreview { url, limit, result } => {
                    self.inflight_hovers.remove(&url);
                    let frame_no = self.current_frame_no;
                    match result {
                        Ok(ImageJobOutput::Static {
                            bitmap,
                            aspect_ratio,
                        }) => {
                            self.failed_urls.remove(&url);
                            let dominated = matches!(self.hover_entries.get(&url), Some(CachedEntry::Static { size_limit: existing, .. }) if {
                                let (ew, eh) = existing.max_dimensions();
                                let (nw, nh) = limit.max_dimensions();
                                ew >= nw && eh >= nh
                            });
                            if !dominated {
                                let seq = self.next_seq();
                                self.insert_hover_entry(
                                    url,
                                    CachedEntry::Static {
                                        bitmap,
                                        aspect_ratio,
                                        last_drawn_frame: frame_no,
                                        last_used_seq: seq,
                                        size_limit: limit,
                                    },
                                );
                            }
                            count += 1;
                        }
                        Ok(ImageJobOutput::Animated(init)) => {
                            self.failed_urls.remove(&url);
                            let mut anim = StreamingAnimatedImage::from_init(*init, now);
                            anim.last_drawn_frame = frame_no;
                            let seq = self.next_seq();
                            self.insert_hover_entry(
                                url,
                                CachedEntry::Animated {
                                    anim: Box::new(anim),
                                    last_used_seq: seq,
                                },
                            );
                            count += 1;
                        }
                        Err(_) => {
                            self.record_failed_url(url, now);
                        }
                    }
                }
                CompletedJob::PickerEmote { url, limit, result } => {
                    self.inflight_picker.remove(&url);
                    let frame_no = self.current_frame_no;
                    match result {
                        Ok(ImageJobOutput::Static {
                            bitmap,
                            aspect_ratio,
                        }) => {
                            self.failed_urls.remove(&url);
                            let dominated_main = matches!(self.entries.get(&url), Some(CachedEntry::Static { size_limit: existing, .. }) if {
                                let (ew, eh) = existing.max_dimensions();
                                let (nw, nh) = limit.max_dimensions();
                                ew >= nw && eh >= nh
                            });
                            let dominated_picker = matches!(self.picker_entries.get(&url), Some(CachedEntry::Static { size_limit: existing, .. }) if {
                                let (ew, eh) = existing.max_dimensions();
                                let (nw, nh) = limit.max_dimensions();
                                ew >= nw && eh >= nh
                            });
                            if !dominated_main && !dominated_picker {
                                let seq = self.next_seq();
                                self.insert_picker_entry(
                                    url,
                                    CachedEntry::Static {
                                        bitmap,
                                        aspect_ratio,
                                        last_drawn_frame: frame_no,
                                        last_used_seq: seq,
                                        size_limit: limit,
                                    },
                                );
                            }
                            count += 1;
                        }
                        Ok(ImageJobOutput::Animated(init)) => {
                            self.failed_urls.remove(&url);
                            if !self.entries.contains_key(&url) {
                                let mut anim = StreamingAnimatedImage::from_init(*init, now);
                                anim.last_drawn_frame = frame_no;
                                let seq = self.next_seq();
                                self.insert_picker_entry(
                                    url,
                                    CachedEntry::Animated {
                                        anim: Box::new(anim),
                                        last_used_seq: seq,
                                    },
                                );
                            }
                            count += 1;
                        }
                        Err(_) => {
                            self.record_failed_url(url, now);
                        }
                    }
                }
                CompletedJob::AnimatedWake { url, result } => {
                    self.inflight_wakes.remove(&url);
                    if let Ok(ImageJobOutput::Animated(init)) = result {
                        if let Some(CachedEntry::Animated { anim, .. }) = self.entries.get_mut(&url)
                        {
                            let delta = anim.apply_wake(*init, now);
                            if delta >= 0 {
                                self.current_memory_bytes =
                                    self.current_memory_bytes.saturating_add(delta as usize);
                            } else {
                                self.current_memory_bytes =
                                    self.current_memory_bytes.saturating_sub((-delta) as usize);
                            }
                            self.evict_images_to_budget(Some(&url));
                            count += 1;
                        } else if let Some(CachedEntry::Animated { anim, .. }) =
                            self.picker_entries.get_mut(&url)
                        {
                            let delta = anim.apply_wake(*init, now);
                            if delta >= 0 {
                                self.current_picker_bytes =
                                    self.current_picker_bytes.saturating_add(delta as usize);
                            } else {
                                self.current_picker_bytes =
                                    self.current_picker_bytes.saturating_sub((-delta) as usize);
                            }
                            self.evict_picker_to_budget(Some(&url));
                            count += 1;
                        }
                    }
                }
                CompletedJob::Avatar {
                    url,
                    diameter_px,
                    result,
                } => {
                    if let Some(set) = self.inflight_avatars.get_mut(&diameter_px) {
                        set.remove(&url);
                    }
                    match result {
                        Ok(bmp) => {
                            self.failed_urls.remove(&url);
                            self.insert_avatar(url, diameter_px, bmp);
                            count += 1;
                        }
                        Err(_) => {
                            self.record_failed_url(url, now);
                        }
                    }
                }
            }
        }
        count
    }

    /// Retrieves a cached inline emote bitmap at the requested scale (`1x` uses compact `1x`
    /// decode bounds; `2x` uses full inline emote bounds), or schedules an off-thread fetch.
    pub fn get_or_request_emote(
        &mut self,
        url: &str,
        scale: InlineEmoteScale,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        self.get_or_request_with_limit(
            url,
            ImageSizeLimit::from_inline_scale(scale),
            current_frame_no,
            runtime,
        )
    }

    /// Retrieves a cached emote bitmap for `EmotePicker` tiles without ever evicting live chat
    /// badges or inline chat emotes from `entries`. Reuses entries already present in `entries`
    /// with zero duplicate decoding, and stores picker-only emotes in the isolated bounded
    /// `picker_entries` LRU.
    pub fn get_or_request_picker_emote(
        &mut self,
        url: &str,
        scale: InlineEmoteScale,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        let limit = ImageSizeLimit::from_inline_scale(scale);
        self.current_frame_no = self.current_frame_no.max(current_frame_no);
        if self.last_runtime.is_none()
            && let Some(handle) = runtime
        {
            self.last_runtime = Some(handle.clone());
        }

        let allow_upgrade = runtime.is_some();

        // 1. Reuse already-cached chat emotes without duplicating memory or decoding.
        if self
            .entries
            .get(url)
            .is_some_and(|e| e.satisfies_limit(limit, allow_upgrade))
        {
            let seq = self.next_seq();
            if let Some(entry) = self.entries.get_mut(url) {
                let (result, wake) = entry.touch_and_read(current_frame_no, seq);
                if let (Some((path, wake_limit)), Some(handle)) = (wake, runtime) {
                    self.schedule_animated_wake(url, path, wake_limit, handle);
                }
                return Some(result);
            }
        }

        // 2. Check the isolated picker LRU.
        if self
            .picker_entries
            .get(url)
            .is_some_and(|e| e.satisfies_limit(limit, allow_upgrade))
        {
            let seq = self.next_seq();
            if let Some(entry) = self.picker_entries.get_mut(url) {
                let (result, wake) = entry.touch_and_read(current_frame_no, seq);
                if let (Some((path, wake_limit)), Some(handle)) = (wake, runtime) {
                    self.schedule_animated_wake(url, path, wake_limit, handle);
                }
                return Some(result);
            }
        }

        if self.check_negative_cache(url, Instant::now()) {
            return None;
        }

        if let Some(handle) = runtime {
            self.schedule_picker_fetch(url, limit, handle);
        }
        None
    }

    /// Retrieves a lazy-loaded high-resolution (`4x`/`3x`) hover preview bitmap from the small
    /// dedicated hover cache, or schedules an off-thread fetch without touching the inline LRU.
    pub fn get_or_request_emote_hover(
        &mut self,
        url: &str,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        self.current_frame_no = self.current_frame_no.max(current_frame_no);
        if self.last_runtime.is_none()
            && let Some(handle) = runtime
        {
            self.last_runtime = Some(handle.clone());
        }

        if self.hover_entries.contains_key(url) {
            let seq = self.next_seq();
            if let Some(entry) = self.hover_entries.get_mut(url) {
                return match entry {
                    CachedEntry::Static {
                        bitmap,
                        aspect_ratio,
                        last_drawn_frame,
                        last_used_seq,
                        size_limit: _,
                    } => {
                        *last_drawn_frame = current_frame_no;
                        *last_used_seq = seq;
                        Some((bitmap.clone(), *aspect_ratio))
                    }
                    CachedEntry::Animated {
                        anim,
                        last_used_seq,
                    } => {
                        *last_used_seq = seq;
                        let aspect = anim.aspect_ratio();
                        let bmp = anim.current_bitmap(current_frame_no).clone();
                        Some((bmp, aspect))
                    }
                };
            }
        }

        if self.check_negative_cache(url, Instant::now()) {
            return None;
        }

        if let Some(handle) = runtime {
            self.schedule_hover_fetch(url, handle);
        }
        None
    }

    /// Retrieves a cached emote bitmap (max 336×112), or schedules an off-thread fetch + decode.
    pub fn get_or_request(
        &mut self,
        url: &str,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        self.get_or_request_with_limit(url, ImageSizeLimit::Emote, current_frame_no, runtime)
    }

    /// Retrieves a cached badge bitmap (max 48×48), or schedules an off-thread fetch + decode.
    pub fn get_or_request_badge(
        &mut self,
        url: &str,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        self.get_or_request_with_limit(url, ImageSizeLimit::Badge, current_frame_no, runtime)
    }

    /// Retrieves a cached link preview bitmap (max 488×328), or schedules an off-thread fetch + decode.
    pub fn get_or_request_preview(
        &mut self,
        url: &str,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        self.get_or_request_with_limit(url, ImageSizeLimit::Preview, current_frame_no, runtime)
    }

    /// Retrieves a cached full-resolution preview bitmap (max 1600×1600), or schedules an off-thread fetch + decode.
    pub fn get_or_request_full_preview(
        &mut self,
        url: &str,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        self.get_or_request_with_limit(url, ImageSizeLimit::FullPreview, current_frame_no, runtime)
    }

    pub fn get_or_request_with_limit(
        &mut self,
        url: &str,
        limit: ImageSizeLimit,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        self.current_frame_no = self.current_frame_no.max(current_frame_no);
        if self.last_runtime.is_none()
            && let Some(handle) = runtime
        {
            self.last_runtime = Some(handle.clone());
        }
        let mut wake_disk_info: Option<(PathBuf, ImageSizeLimit)> = None;

        if self.entries.contains_key(url) {
            let seq = self.next_seq();
            if let Some(entry) = self.entries.get_mut(url) {
                let out = match entry {
                    CachedEntry::Static {
                        bitmap,
                        aspect_ratio,
                        last_drawn_frame,
                        last_used_seq,
                        size_limit: stored_limit,
                    } => {
                        let (sw, sh) = stored_limit.max_dimensions();
                        let (rw, rh) = limit.max_dimensions();
                        if (rw > sw || rh > sh) && runtime.is_some() {
                            None
                        } else {
                            *last_drawn_frame = current_frame_no;
                            *last_used_seq = seq;
                            Some((bitmap.clone(), *aspect_ratio))
                        }
                    }
                    CachedEntry::Animated {
                        anim,
                        last_used_seq,
                    } => {
                        *last_used_seq = seq;
                        let aspect = anim.aspect_ratio();
                        let bmp = anim.current_bitmap(current_frame_no).clone();
                        if anim.is_hibernated()
                            && let Some(path) = &anim.disk_cache_path
                        {
                            wake_disk_info = Some((path.clone(), anim.size_limit));
                        }
                        Some((bmp, aspect))
                    }
                };
                if let Some(result) = out {
                    if let (Some((path, wake_limit)), Some(handle)) = (wake_disk_info, runtime) {
                        self.schedule_animated_wake(url, path, wake_limit, handle);
                    }
                    return Some(result);
                }
            }
        }

        // Promote a picker-cached emote into the primary chat LRU on hit (zero duplicate decode).
        if self
            .picker_entries
            .get(url)
            .is_some_and(|e| e.satisfies_limit(limit, runtime.is_some()))
            && let Some(mut promoted) = self.picker_entries.remove(url)
        {
            self.current_picker_bytes = self
                .current_picker_bytes
                .saturating_sub(promoted.approx_bytes());
            let seq = self.next_seq();
            let (result, wake) = promoted.touch_and_read(current_frame_no, seq);
            self.insert_entry(url.to_string(), promoted);
            if let (Some((path, wake_limit)), Some(handle)) = (wake, runtime) {
                self.schedule_animated_wake(url, path, wake_limit, handle);
            }
            return Some(result);
        }

        if self.check_negative_cache(url, Instant::now()) {
            return None;
        }

        // Synchronously decode embedded `kick-badge://*` role/gift SVGs so Kick role badges
        // render on frame 1 with zero network round-trips.
        if url.starts_with("kick-badge://") {
            if let Some(svg) = kick_badge_svg(url)
                && let Ok(bitmap) = rasterize_color_svg(svg, 36, 36)
            {
                let seq = self.next_seq();
                self.insert_entry(
                    url.to_string(),
                    CachedEntry::Static {
                        bitmap: bitmap.clone(),
                        aspect_ratio: 1.0,
                        last_drawn_frame: current_frame_no,
                        last_used_seq: seq,
                        size_limit: ImageSizeLimit::Badge,
                    },
                );
                return Some((bitmap, 1.0));
            }
            self.record_failed_url(url.to_string(), Instant::now());
            return None;
        }

        if let Some(handle) = runtime {
            self.schedule_image_fetch(url, limit, handle);
        }
        None
    }

    /// Retrieves a pre-masked circular avatar bitmap cached by `(url, diameter_px)` with zero
    /// heap allocation on cache hit, or schedules a background fetch + downscale + circular mask.
    pub fn get_or_request_avatar(
        &mut self,
        url: &str,
        diameter_px: u32,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<Bitmap> {
        let d = diameter_px.clamp(8, 512);
        let frame_no = self.current_frame_no;
        let next_seq = self.use_seq.wrapping_add(1);
        if let Some(entry) = self
            .avatars
            .get_mut(&d)
            .and_then(|by_url| by_url.get_mut(url))
        {
            self.use_seq = next_seq;
            entry.last_drawn_frame = frame_no;
            entry.last_used_seq = next_seq;
            return Some(entry.bitmap.clone());
        }

        if self.check_negative_cache(url, Instant::now()) {
            return None;
        }
        if let Some(handle) = runtime {
            self.schedule_avatar_fetch(url, d, handle);
        }
        None
    }

    /// Evicts stale off-screen image and avatar entries (oldest `last_drawn_frame` first) whose
    /// `last_drawn_frame + stale_frames < current_frame_no` until byte usage drops within targets.
    /// Disk-backed animated images re-hydrate on demand when scrolled back into view.
    pub fn trim_offscreen(
        &mut self,
        stale_frames: u64,
        target_image_bytes: usize,
        target_avatar_bytes: usize,
    ) -> usize {
        let now_frame = self.current_frame_no;
        let mut freed = 0usize;

        if self.current_memory_bytes > target_image_bytes {
            let mut candidates: Vec<(u64, String)> = self
                .entries
                .iter()
                .filter_map(|(k, v)| {
                    let last = v.last_drawn_frame();
                    (last.saturating_add(stale_frames) < now_frame).then(|| (last, k.clone()))
                })
                .collect();
            candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

            for (_, key) in candidates {
                if self.current_memory_bytes <= target_image_bytes {
                    break;
                }
                if let Some(evicted) = self.entries.remove(&key) {
                    let bytes = evicted.approx_bytes();
                    self.current_memory_bytes = self.current_memory_bytes.saturating_sub(bytes);
                    freed = freed.saturating_add(bytes);
                }
            }
        }

        if self.current_avatar_bytes > target_avatar_bytes {
            let mut candidates: Vec<(u64, u32, String)> = Vec::new();
            for (&d, by_url) in &self.avatars {
                for (url, entry) in by_url {
                    if entry.last_drawn_frame.saturating_add(stale_frames) < now_frame {
                        candidates.push((entry.last_drawn_frame, d, url.clone()));
                    }
                }
            }
            candidates.sort_unstable_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });

            for (_, d, url) in candidates {
                if self.current_avatar_bytes <= target_avatar_bytes {
                    break;
                }
                if let Some(by_url) = self.avatars.get_mut(&d)
                    && let Some(evicted) = by_url.remove(&url)
                {
                    self.avatar_count = self.avatar_count.saturating_sub(1);
                    let bytes = evicted.approx_bytes();
                    self.current_avatar_bytes = self.current_avatar_bytes.saturating_sub(bytes);
                    freed = freed.saturating_add(bytes);
                }
            }
        }

        // Evict stale hover tooltip previews completely so 4x hover assets never linger in RAM.
        let stale_hovers: Vec<String> = self
            .hover_entries
            .iter()
            .filter(|(_, v)| v.last_drawn_frame().saturating_add(stale_frames) < now_frame)
            .map(|(k, _)| k.clone())
            .collect();
        for key in stale_hovers {
            if let Some(evicted) = self.hover_entries.remove(&key) {
                let bytes = evicted.approx_bytes();
                self.current_hover_bytes = self.current_hover_bytes.saturating_sub(bytes);
                freed = freed.saturating_add(bytes);
            }
        }

        // Evict stale picker-only entries so EmotePicker tiles release RAM once closed/off-screen.
        let stale_picker: Vec<String> = self
            .picker_entries
            .iter()
            .filter(|(_, v)| v.last_drawn_frame().saturating_add(stale_frames) < now_frame)
            .map(|(k, _)| k.clone())
            .collect();
        for key in stale_picker {
            if let Some(evicted) = self.picker_entries.remove(&key) {
                let bytes = evicted.approx_bytes();
                self.current_picker_bytes = self.current_picker_bytes.saturating_sub(bytes);
                freed = freed.saturating_add(bytes);
            }
        }

        freed
    }

    /// Advances all visible animated WebP/GIF animations whose `last_drawn_frame` is within
    /// 4 frames of `current_frame_no`, coalescing nearly-due staggered emotes (within
    /// `ANIMATION_COALESCE_WINDOW`) whenever at least one emote is due so multiple emotes lock in
    /// phase instead of waking the UI thread a few milliseconds apart. Hibernates any disk-backed
    /// animated entry not drawn within the last 90 frames (`ANIMATION_HIBERNATE_FRAMES`), and
    /// evicts idle `4x` hover preview entries after `HOVER_CACHE_STALE_FRAMES`.
    pub fn advance_animations(&mut self, now: Instant, current_frame_no: u64) -> Option<Duration> {
        let mut earliest: Option<Duration> = None;
        let mut freed_total = 0usize;
        let mut any_due = false;

        for entry in self.entries.values_mut() {
            if let CachedEntry::Animated { anim, .. } = entry {
                let stale_offscreen = if anim.last_drawn_frame > 0 {
                    anim.last_drawn_frame
                        .saturating_add(ANIMATION_HIBERNATE_FRAMES)
                        < current_frame_no
                } else {
                    current_frame_no > ANIMATION_HIBERNATE_FRAMES
                };
                if stale_offscreen {
                    freed_total = freed_total.saturating_add(anim.hibernate());
                    continue;
                }
                if anim.is_hibernated() || !anim.is_recently_drawn(current_frame_no) {
                    continue;
                }
                if now >= anim.next_frame_at() {
                    any_due = true;
                }
            }
        }

        // Fast idle eviction for hover preview entries (both static and animated) once unhovered.
        let mut stale_hovers = Vec::new();
        for (url, entry) in &self.hover_entries {
            let last = entry.last_drawn_frame();
            let is_stale = if last > 0 {
                last.saturating_add(HOVER_CACHE_STALE_FRAMES) < current_frame_no
            } else {
                current_frame_no > HOVER_CACHE_STALE_FRAMES
            };
            if is_stale {
                stale_hovers.push(url.clone());
            } else if let CachedEntry::Animated { anim, .. } = entry
                && !anim.is_hibernated()
                && anim.is_recently_drawn(current_frame_no)
                && now >= anim.next_frame_at()
            {
                any_due = true;
            }
        }
        for url in stale_hovers {
            if let Some(evicted) = self.hover_entries.remove(&url) {
                self.current_hover_bytes = self
                    .current_hover_bytes
                    .saturating_sub(evicted.approx_bytes());
            }
        }

        // Idle eviction for picker-only entries once the EmotePicker closes or rows scroll away.
        let mut stale_picker = Vec::new();
        for (url, entry) in &self.picker_entries {
            let last = entry.last_drawn_frame();
            let is_stale = if last > 0 {
                last.saturating_add(PICKER_CACHE_STALE_FRAMES) < current_frame_no
            } else {
                current_frame_no > PICKER_CACHE_STALE_FRAMES
            };
            if is_stale {
                stale_picker.push(url.clone());
            } else if let CachedEntry::Animated { anim, .. } = entry
                && !anim.is_hibernated()
                && anim.is_recently_drawn(current_frame_no)
                && now >= anim.next_frame_at()
            {
                any_due = true;
            }
        }
        for url in stale_picker {
            if let Some(evicted) = self.picker_entries.remove(&url) {
                self.current_picker_bytes = self
                    .current_picker_bytes
                    .saturating_sub(evicted.approx_bytes());
            }
        }

        let lookahead = if any_due {
            ANIMATION_COALESCE_WINDOW
        } else {
            Duration::ZERO
        };

        let rt = self
            .last_runtime
            .clone()
            .or_else(|| tokio::runtime::Handle::try_current().ok());
        let sem = &self.semaphore;

        for entry in self
            .entries
            .values_mut()
            .chain(self.hover_entries.values_mut())
            .chain(self.picker_entries.values_mut())
        {
            if let CachedEntry::Animated { anim, .. } = entry {
                if anim.is_hibernated() || !anim.is_recently_drawn(current_frame_no) {
                    continue;
                }
                if any_due {
                    anim.advance_with_lookahead(now, current_frame_no, lookahead);
                }
                if let Some(handle) = rt.as_ref() {
                    anim.prefetch_next(handle, sem);
                }
                let remaining = anim.next_frame_at().saturating_duration_since(now);
                earliest = Some(match earliest {
                    Some(prev) => prev.min(remaining),
                    None => remaining,
                });
            }
        }
        if freed_total > 0 {
            self.current_memory_bytes = self.current_memory_bytes.saturating_sub(freed_total);
        }
        earliest
    }

    /// Computes the earliest repaint delay across currently visible animated images without
    /// advancing frames. Returns `None` when idle (no visible animated images).
    pub fn next_due_repaint_delay(&self, now: Instant, current_frame_no: u64) -> Option<Duration> {
        let mut earliest: Option<Duration> = None;
        for entry in self
            .entries
            .values()
            .chain(self.hover_entries.values())
            .chain(self.picker_entries.values())
        {
            if let CachedEntry::Animated { anim, .. } = entry {
                if anim.is_hibernated() || !anim.is_recently_drawn(current_frame_no) {
                    continue;
                }
                let remaining = anim.next_frame_at().saturating_duration_since(now);
                earliest = Some(match earliest {
                    Some(prev) => prev.min(remaining),
                    None => remaining,
                });
            }
        }
        earliest
    }

    pub fn animated_frame_decodes(&self, url: &str) -> Option<u64> {
        match self.entries.get(url) {
            Some(CachedEntry::Animated { anim, .. }) => Some(anim.frame_decodes()),
            _ => None,
        }
    }

    pub fn animated_main_thread_decodes(&self, url: &str) -> Option<u64> {
        match self.entries.get(url) {
            Some(CachedEntry::Animated { anim, .. }) => Some(anim.main_thread_decodes()),
            _ => None,
        }
    }

    pub fn is_animated_predecoded_ring(&self, url: &str) -> Option<bool> {
        match self.entries.get(url) {
            Some(CachedEntry::Animated { anim, .. }) => Some(anim.is_predecoded_ring()),
            _ => None,
        }
    }

    pub fn is_animated_hibernated(&self, url: &str) -> Option<bool> {
        match self.entries.get(url) {
            Some(CachedEntry::Animated { anim, .. }) => Some(anim.is_hibernated()),
            _ => None,
        }
    }

    pub fn stats(&self) -> (usize, usize, usize) {
        let inflight_avatars: usize = self.inflight_avatars.values().map(HashSet::len).sum();
        (
            self.entries.len(),
            self.avatar_count,
            self.inflight_images.len()
                + self.inflight_hovers.len()
                + self.inflight_picker.len()
                + inflight_avatars
                + self.inflight_wakes.len(),
        )
    }

    pub fn hover_stats(&self) -> (usize, usize) {
        (self.hover_entries.len(), self.inflight_hovers.len())
    }

    pub fn hover_memory_bytes(&self) -> usize {
        self.current_hover_bytes
    }

    pub fn picker_stats(&self) -> (usize, usize) {
        (self.picker_entries.len(), self.inflight_picker.len())
    }

    pub fn picker_memory_bytes(&self) -> usize {
        self.current_picker_bytes
    }

    pub fn memory_bytes(&self) -> (usize, usize) {
        (self.current_memory_bytes, self.current_avatar_bytes)
    }

    pub fn image_memory_bytes(&self) -> usize {
        self.current_memory_bytes
    }

    pub fn avatar_bytes(&self) -> usize {
        self.current_avatar_bytes
    }

    fn schedule_image_fetch(
        &mut self,
        url: &str,
        limit: ImageSizeLimit,
        handle: &tokio::runtime::Handle,
    ) {
        if self.inflight_images.contains(url) || !is_http_or_https(url) {
            return;
        }
        self.inflight_images.insert(url.to_string());
        let url_owned = url.to_string();
        let client = self.client.clone();
        let cache_dir = self.cache_dir.clone();
        let sem = Arc::clone(&self.semaphore);
        let tx = self.tx.clone();
        let waker = self.waker.clone();

        handle.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let fetched = fetch_or_read_disk(&client, &cache_dir, &url_owned).await;
            let disk_path = disk_cache_path(&cache_dir, &url_owned);
            let result = match fetched {
                Ok(bytes) => {
                    let dp = disk_path.exists().then_some(disk_path);
                    tokio::task::spawn_blocking(move || decode_job_output(bytes, limit, dp))
                        .await
                        .unwrap_or_else(|e| Err(format!("decode join error: {e}")))
                }
                Err(err) => Err(err),
            };
            let is_ok = result.is_ok();
            let _ = tx.send(CompletedJob::Image {
                url: url_owned,
                limit,
                result,
            });
            // Never wake the UI thread for failed fetches (404s, network errors, invalid images).
            if is_ok {
                waker.wake();
            }
        });
    }

    fn schedule_hover_fetch(&mut self, url: &str, handle: &tokio::runtime::Handle) {
        if self.inflight_hovers.contains(url) || !is_http_or_https(url) {
            return;
        }
        self.inflight_hovers.insert(url.to_string());
        let url_owned = url.to_string();
        let client = self.client.clone();
        let cache_dir = self.cache_dir.clone();
        let sem = Arc::clone(&self.semaphore);
        let tx = self.tx.clone();
        let waker = self.waker.clone();

        handle.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let fetched = fetch_or_read_disk(&client, &cache_dir, &url_owned).await;
            let disk_path = disk_cache_path(&cache_dir, &url_owned);
            let result = match fetched {
                Ok(bytes) => {
                    let dp = disk_path.exists().then_some(disk_path);
                    tokio::task::spawn_blocking(move || {
                        decode_job_output(bytes, ImageSizeLimit::EmoteHover, dp)
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("hover decode join error: {e}")))
                }
                Err(err) => Err(err),
            };
            let is_ok = result.is_ok();
            let _ = tx.send(CompletedJob::HoverPreview {
                url: url_owned,
                limit: ImageSizeLimit::EmoteHover,
                result,
            });
            if is_ok {
                waker.wake();
            }
        });
    }

    fn schedule_picker_fetch(
        &mut self,
        url: &str,
        limit: ImageSizeLimit,
        handle: &tokio::runtime::Handle,
    ) {
        if self.inflight_picker.contains(url)
            || self.inflight_images.contains(url)
            || !is_http_or_https(url)
        {
            return;
        }
        self.inflight_picker.insert(url.to_string());
        let url_owned = url.to_string();
        let client = self.client.clone();
        let cache_dir = self.cache_dir.clone();
        let sem = Arc::clone(&self.semaphore);
        let tx = self.tx.clone();
        let waker = self.waker.clone();

        handle.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let fetched = fetch_or_read_disk(&client, &cache_dir, &url_owned).await;
            let disk_path = disk_cache_path(&cache_dir, &url_owned);
            let result = match fetched {
                Ok(bytes) => {
                    let dp = disk_path.exists().then_some(disk_path);
                    tokio::task::spawn_blocking(move || decode_job_output(bytes, limit, dp))
                        .await
                        .unwrap_or_else(|e| Err(format!("picker decode join error: {e}")))
                }
                Err(err) => Err(err),
            };
            let is_ok = result.is_ok();
            let _ = tx.send(CompletedJob::PickerEmote {
                url: url_owned,
                limit,
                result,
            });
            if is_ok {
                waker.wake();
            }
        });
    }

    fn schedule_animated_wake(
        &mut self,
        url: &str,
        disk_path: PathBuf,
        size_limit: ImageSizeLimit,
        handle: &tokio::runtime::Handle,
    ) {
        if !self.inflight_wakes.insert(url.to_string()) {
            return;
        }
        let url_owned = url.to_string();
        let sem = Arc::clone(&self.semaphore);
        let tx = self.tx.clone();
        let waker = self.waker.clone();

        handle.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let result = match tokio::fs::read(&disk_path).await {
                Ok(bytes) if !bytes.is_empty() => tokio::task::spawn_blocking(move || {
                    decode_job_output(bytes, size_limit, Some(disk_path))
                })
                .await
                .unwrap_or_else(|e| Err(format!("wake join error: {e}"))),
                Ok(_) => Err("empty disk cache file".to_string()),
                Err(e) => Err(format!("disk read failed: {e}")),
            };
            let is_ok = result.is_ok();
            let _ = tx.send(CompletedJob::AnimatedWake {
                url: url_owned,
                result,
            });
            if is_ok {
                waker.wake();
            }
        });
    }

    fn schedule_avatar_fetch(
        &mut self,
        url: &str,
        diameter_px: u32,
        handle: &tokio::runtime::Handle,
    ) {
        if self
            .inflight_avatars
            .get(&diameter_px)
            .is_some_and(|set| set.contains(url))
            || !is_http_or_https(url)
        {
            return;
        }
        let url_owned = url.to_string();
        self.inflight_avatars
            .entry(diameter_px)
            .or_default()
            .insert(url_owned.clone());
        let client = self.client.clone();
        let cache_dir = self.cache_dir.clone();
        let sem = Arc::clone(&self.semaphore);
        let tx = self.tx.clone();
        let waker = self.waker.clone();

        handle.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let fetched = fetch_or_read_disk(&client, &cache_dir, &url_owned).await;
            let result = match fetched {
                Ok(bytes) => tokio::task::spawn_blocking(move || {
                    make_circular_avatar_bitmap(&bytes, diameter_px).map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(format!("avatar join error: {e}"))),
                Err(err) => Err(err),
            };
            let is_ok = result.is_ok();
            let _ = tx.send(CompletedJob::Avatar {
                url: url_owned,
                diameter_px,
                result,
            });
            if is_ok {
                waker.wake();
            }
        });
    }

    fn evict_images_to_budget(&mut self, protected_key: Option<&str>) {
        while self.entries.len() > 1
            && (self.entries.len() > self.max_entries
                || self.current_memory_bytes > self.max_memory_bytes)
        {
            let victim = self
                .entries
                .iter()
                .filter(|(k, _)| protected_key != Some(k.as_str()))
                .min_by_key(|(_, v)| v.last_used_seq())
                .map(|(k, _)| k.clone());
            let Some(oldest) = victim else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&oldest) {
                self.current_memory_bytes = self
                    .current_memory_bytes
                    .saturating_sub(evicted.approx_bytes());
            }
        }
    }

    fn insert_entry(&mut self, key: String, entry: CachedEntry) {
        let new_bytes = entry.approx_bytes();
        if let Some(prev) = self.entries.insert(key.clone(), entry) {
            self.current_memory_bytes = self
                .current_memory_bytes
                .saturating_sub(prev.approx_bytes())
                .saturating_add(new_bytes);
        } else {
            self.current_memory_bytes = self.current_memory_bytes.saturating_add(new_bytes);
        }
        self.evict_images_to_budget(Some(&key));
    }

    fn evict_hover_to_budget(&mut self, protected_key: Option<&str>) {
        while self.hover_entries.len() > 1
            && (self.hover_entries.len() > self.max_hover_entries
                || self.current_hover_bytes > self.max_hover_bytes)
        {
            let victim = self
                .hover_entries
                .iter()
                .filter(|(k, _)| protected_key != Some(k.as_str()))
                .min_by_key(|(_, v)| v.last_used_seq())
                .map(|(k, _)| k.clone());
            let Some(oldest) = victim else {
                break;
            };
            if let Some(evicted) = self.hover_entries.remove(&oldest) {
                self.current_hover_bytes = self
                    .current_hover_bytes
                    .saturating_sub(evicted.approx_bytes());
            }
        }
    }

    fn insert_hover_entry(&mut self, key: String, entry: CachedEntry) {
        let new_bytes = entry.approx_bytes();
        if let Some(prev) = self.hover_entries.insert(key.clone(), entry) {
            self.current_hover_bytes = self
                .current_hover_bytes
                .saturating_sub(prev.approx_bytes())
                .saturating_add(new_bytes);
        } else {
            self.current_hover_bytes = self.current_hover_bytes.saturating_add(new_bytes);
        }
        self.evict_hover_to_budget(Some(&key));
    }

    fn evict_picker_to_budget(&mut self, protected_key: Option<&str>) {
        while self.picker_entries.len() > 1
            && (self.picker_entries.len() > self.max_picker_entries
                || self.current_picker_bytes > self.max_picker_bytes)
        {
            let victim = self
                .picker_entries
                .iter()
                .filter(|(k, _)| protected_key != Some(k.as_str()))
                .min_by_key(|(_, v)| v.last_used_seq())
                .map(|(k, _)| k.clone());
            let Some(oldest) = victim else {
                break;
            };
            if let Some(evicted) = self.picker_entries.remove(&oldest) {
                self.current_picker_bytes = self
                    .current_picker_bytes
                    .saturating_sub(evicted.approx_bytes());
            }
        }
    }

    fn insert_picker_entry(&mut self, key: String, entry: CachedEntry) {
        let new_bytes = entry.approx_bytes();
        if let Some(prev) = self.picker_entries.insert(key.clone(), entry) {
            self.current_picker_bytes = self
                .current_picker_bytes
                .saturating_sub(prev.approx_bytes())
                .saturating_add(new_bytes);
        } else {
            self.current_picker_bytes = self.current_picker_bytes.saturating_add(new_bytes);
        }
        self.evict_picker_to_budget(Some(&key));
    }

    fn insert_avatar(&mut self, url: String, diameter_px: u32, bitmap: Bitmap) {
        let seq = self.next_seq();
        let entry = AvatarEntry {
            bitmap,
            last_drawn_frame: self.current_frame_no,
            last_used_seq: seq,
        };
        let new_bytes = entry.approx_bytes();
        let by_url = self.avatars.entry(diameter_px).or_default();
        if let Some(prev) = by_url.insert(url.clone(), entry) {
            self.current_avatar_bytes = self
                .current_avatar_bytes
                .saturating_sub(prev.approx_bytes())
                .saturating_add(new_bytes);
        } else {
            self.avatar_count += 1;
            self.current_avatar_bytes = self.current_avatar_bytes.saturating_add(new_bytes);
        }

        while self.avatar_count > 1
            && (self.avatar_count > self.max_avatar_entries
                || self.current_avatar_bytes > self.max_avatar_bytes)
        {
            let mut victim: Option<(u64, u32, String)> = None;
            for (&d, map) in &self.avatars {
                for (k, v) in map {
                    if d == diameter_px && k == &url {
                        continue;
                    }
                    if victim
                        .as_ref()
                        .is_none_or(|(best, _, _)| v.last_used_seq < *best)
                    {
                        victim = Some((v.last_used_seq, d, k.clone()));
                    }
                }
            }
            let Some((_, vd, vurl)) = victim else {
                break;
            };
            if let Some(map) = self.avatars.get_mut(&vd)
                && let Some(evicted) = map.remove(&vurl)
            {
                self.avatar_count = self.avatar_count.saturating_sub(1);
                self.current_avatar_bytes = self
                    .current_avatar_bytes
                    .saturating_sub(evicted.approx_bytes());
            }
        }
    }
}

fn decode_job_output(
    bytes: Vec<u8>,
    limit: ImageSizeLimit,
    disk_cache_path: Option<PathBuf>,
) -> Result<ImageJobOutput, String> {
    if is_webp(&bytes) || is_gif(&bytes) {
        let shared: Arc<[u8]> = Arc::from(bytes);
        if let Ok(Some(init)) = decode_animated_init(Arc::clone(&shared), disk_cache_path, limit) {
            return Ok(ImageJobOutput::Animated(Box::new(init)));
        }
        let (max_w, max_h) = limit.max_dimensions();
        if is_webp(&shared)
            && let Ok(bmp) = Bitmap::from_webp(&shared)
        {
            let (bitmap, aspect_ratio) =
                downscale_bitmap_if_needed(bmp, max_w, max_h).map_err(|e| e.to_string())?;
            return Ok(ImageJobOutput::Static {
                bitmap,
                aspect_ratio,
            });
        }
        let dyn_img = image::load_from_memory(&shared).map_err(|e| e.to_string())?;
        let (bitmap, aspect_ratio) =
            downscale_dynamic_image_if_needed(dyn_img, max_w, max_h).map_err(|e| e.to_string())?;
        return Ok(ImageJobOutput::Static {
            bitmap,
            aspect_ratio,
        });
    }

    match decode_image_bytes_with_limit(bytes, Instant::now(), limit).map_err(|e| e.to_string())? {
        DecodedImage::Static {
            bitmap,
            aspect_ratio,
        } => Ok(ImageJobOutput::Static {
            bitmap,
            aspect_ratio,
        }),
        DecodedImage::Animated(_) => {
            Err("unexpected animated branch for static format".to_string())
        }
    }
}

fn is_http_or_https(url: &str) -> bool {
    url::Url::parse(url)
        .is_ok_and(|u| (u.scheme() == "http" || u.scheme() == "https") && u.host_str().is_some())
}

fn disk_cache_path(cache_dir: &Path, url: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    cache_dir.join(format!("{hex}.img"))
}

async fn fetch_or_read_disk(
    client: &reqwest::Client,
    cache_dir: &Path,
    url: &str,
) -> Result<Vec<u8>, String> {
    let path = disk_cache_path(cache_dir, url);
    if let Ok(cached) = tokio::fs::read(&path).await
        && !cached.is_empty()
    {
        return Ok(cached);
    }

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("http error: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("http status {}", response.status()));
    }
    if let Some(len) = response.content_length()
        && len as usize > MAX_IMAGE_DOWNLOAD_BYTES
    {
        return Err("image too large".to_string());
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("body read failed: {e}"))?;
    if bytes.len() > MAX_IMAGE_DOWNLOAD_BYTES {
        return Err("image too large".to_string());
    }
    let vec = bytes.to_vec();
    let tmp_path = path.with_extension("tmp");
    if tokio::fs::write(&tmp_path, &vec).await.is_ok() {
        let _ = tokio::fs::rename(&tmp_path, &path).await;
    }
    Ok(vec)
}

/// Helper to build a valid multi-frame animated GIF in memory (useful for tests or encoding).
pub fn encode_animated_gif(frames_rgba: &[(u32, u32, Vec<u8>, u32)]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut out);
        encoder
            .set_repeat(image::codecs::gif::Repeat::Infinite)
            .map_err(|e| e.to_string())?;
        for (w, h, rgba, delay_ms) in frames_rgba {
            let buf = image::RgbaImage::from_raw(*w, *h, rgba.clone())
                .ok_or_else(|| "invalid frame dimensions".to_string())?;
            let frame = image::Frame::from_parts(
                buf,
                0,
                0,
                image::Delay::from_numer_denom_ms(*delay_ms, 1),
            );
            encoder.encode_frame(frame).map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}
