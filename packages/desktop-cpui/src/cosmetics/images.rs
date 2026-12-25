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

pub const MIN_FRAME_DELAY_MS: u64 = 20;
pub const MAX_FRAME_DELAY_MS: u64 = 2_000;
pub const ANIMATION_COALESCE_WINDOW: Duration = Duration::from_millis(12);
pub const MIN_ANIMATION_REPAINT_INTERVAL: Duration = Duration::from_millis(33);
pub const ANIMATION_VISIBILITY_WINDOW_FRAMES: u64 = 4;
pub const ANIMATION_HIBERNATE_FRAMES: u64 = 90;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSizeLimit {
    Emote,
    Badge,
    Preview,
}

impl ImageSizeLimit {
    pub fn max_dimensions(self) -> (u32, u32) {
        match self {
            Self::Emote => (MAX_EMOTE_WIDTH, MAX_EMOTE_HEIGHT),
            Self::Badge => (MAX_BADGE_DIM, MAX_BADGE_DIM),
            Self::Preview => (MAX_PREVIEW_WIDTH, MAX_PREVIEW_HEIGHT),
        }
    }

    pub fn svg_target_px(self) -> u32 {
        match self {
            Self::Badge => MAX_BADGE_DIM,
            Self::Emote => 64,
            Self::Preview => 256,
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

enum AnimatedDecoder {
    Webp {
        decoder: Box<WebPDecoder<Cursor<Arc<[u8]>>>>,
        raw_buf: Vec<u8>,
        src_width: u32,
        src_height: u32,
        has_alpha: bool,
        num_frames: u32,
        frame_index: u32,
    },
    Gif {
        /// Lazily opened on the first `advance()` so frame 0 decoding happens completely off-thread
        /// and `Frames<'static>` (`!Send`) is never built until frame 1 is actually due.
        frames: Option<image::Frames<'static>>,
        frame_index: u32,
    },
    Hibernated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnimatedFormat {
    Webp,
    Gif,
}

/// Memory-efficient streaming animated WebP / GIF decoder that keeps only compressed bytes
/// (`Arc<[u8]>`) and the single currently displayed `cpui::Bitmap` in RAM while visible, and
/// hibernates its decoder + compressed bytes when off-screen for > 90 frames.
pub struct StreamingAnimatedImage {
    format: AnimatedFormat,
    bytes: Option<Arc<[u8]>>,
    disk_cache_path: Option<PathBuf>,
    width: u32,
    height: u32,
    current: Bitmap,
    next_frame_at: Instant,
    last_drawn_frame: u64,
    frame_decodes: u64,
    decoder: AnimatedDecoder,
}

impl StreamingAnimatedImage {
    /// Opens an animated WebP or animated GIF from compressed bytes.
    /// Returns `Ok(None)` if the image is a valid single-frame static image (caller should
    /// store it as static). Returns `Err` if bytes cannot be decoded as animated WebP/GIF.
    pub fn open(
        bytes: impl Into<Arc<[u8]>>,
        now: Instant,
    ) -> Result<Option<Self>, ImagePipelineError> {
        Self::open_with_disk_path(bytes, None, now)
    }

    pub fn open_with_disk_path(
        bytes: impl Into<Arc<[u8]>>,
        disk_cache_path: Option<PathBuf>,
        now: Instant,
    ) -> Result<Option<Self>, ImagePipelineError> {
        let bytes: Arc<[u8]> = bytes.into();
        if is_webp(&bytes) {
            return Self::open_webp(bytes, disk_cache_path, now);
        }
        if is_gif(&bytes) {
            return Self::open_gif(bytes, disk_cache_path, now);
        }
        Ok(None)
    }

    fn open_webp(
        bytes: Arc<[u8]>,
        disk_cache_path: Option<PathBuf>,
        now: Instant,
    ) -> Result<Option<Self>, ImagePipelineError> {
        let mut decoder = WebPDecoder::new(Cursor::new(Arc::clone(&bytes)))
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let num_frames = decoder.num_frames();
        if !decoder.is_animated() || num_frames <= 1 {
            return Ok(None);
        }
        let (src_width, src_height) = decoder.dimensions();
        let has_alpha = decoder.has_alpha();
        let buf_size = decoder
            .output_buffer_size()
            .ok_or_else(|| ImagePipelineError::Decode("webp dimensions overflow".to_string()))?;
        let mut raw_buf = vec![0u8; buf_size];
        let delay_ms = decoder
            .read_frame(&mut raw_buf)
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let rgba = rgb_or_rgba_to_rgba(&raw_buf, src_width, src_height, has_alpha);
        let (width, height, rgba) =
            downscale_rgba_if_needed(rgba, src_width, src_height, MAX_ANIMATED_DIM);
        let current = Bitmap::from_rgba(width, height, rgba)
            .ok_or_else(|| ImagePipelineError::Decode("invalid webp frame buffer".to_string()))?;
        let delay = clamp_delay_ms(u64::from(delay_ms));
        Ok(Some(Self {
            format: AnimatedFormat::Webp,
            bytes: Some(bytes),
            disk_cache_path,
            width,
            height,
            current,
            next_frame_at: now + delay,
            last_drawn_frame: 0,
            frame_decodes: 1,
            decoder: AnimatedDecoder::Webp {
                decoder: Box::new(decoder),
                raw_buf,
                src_width,
                src_height,
                has_alpha,
                num_frames,
                frame_index: 1,
            },
        }))
    }

    fn open_gif(
        bytes: Arc<[u8]>,
        disk_cache_path: Option<PathBuf>,
        now: Instant,
    ) -> Result<Option<Self>, ImagePipelineError> {
        let decoder = GifDecoder::new(Cursor::new(Arc::clone(&bytes)))
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let mut frames = decoder.into_frames();
        let first = match frames.next() {
            Some(Ok(frame)) => frame,
            Some(Err(e)) => return Err(ImagePipelineError::Decode(e.to_string())),
            None => return Err(ImagePipelineError::Decode("empty gif".to_string())),
        };
        let (src_width, src_height) = first.buffer().dimensions();
        let delay_ms = gif_frame_delay_ms(&first);
        let (width, height, rgba) = downscale_rgba_if_needed(
            first.into_buffer().into_raw(),
            src_width,
            src_height,
            MAX_ANIMATED_DIM,
        );
        let current = Bitmap::from_rgba(width, height, rgba)
            .ok_or_else(|| ImagePipelineError::Decode("invalid gif frame buffer".to_string()))?;

        if !gif_has_multiple_frames(&bytes) {
            return Ok(None);
        }

        Ok(Some(Self {
            format: AnimatedFormat::Gif,
            bytes: Some(bytes),
            disk_cache_path,
            width,
            height,
            current,
            next_frame_at: now + clamp_delay_ms(delay_ms),
            last_drawn_frame: 0,
            frame_decodes: 1,
            decoder: AnimatedDecoder::Gif {
                frames: Some(frames),
                frame_index: 1,
            },
        }))
    }

    fn from_worker_webp(init: DecodedWebpInit, now: Instant) -> Self {
        Self {
            format: AnimatedFormat::Webp,
            bytes: Some(init.bytes),
            disk_cache_path: init.disk_cache_path,
            width: init.width,
            height: init.height,
            current: init.current,
            next_frame_at: now + init.first_delay,
            last_drawn_frame: 0,
            frame_decodes: 1,
            decoder: AnimatedDecoder::Webp {
                decoder: init.decoder,
                raw_buf: init.raw_buf,
                src_width: init.src_width,
                src_height: init.src_height,
                has_alpha: init.has_alpha,
                num_frames: init.num_frames,
                frame_index: 1,
            },
        }
    }

    fn from_worker_gif(init: DecodedGifInit, now: Instant) -> Self {
        Self {
            format: AnimatedFormat::Gif,
            bytes: Some(init.bytes),
            disk_cache_path: init.disk_cache_path,
            width: init.width,
            height: init.height,
            current: init.current,
            next_frame_at: now + init.first_delay,
            last_drawn_frame: 0,
            frame_decodes: 1,
            decoder: AnimatedDecoder::Gif {
                frames: None,
                frame_index: 1,
            },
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

    pub fn frame_decodes(&self) -> u64 {
        self.frame_decodes
    }

    pub fn is_hibernated(&self) -> bool {
        matches!(self.decoder, AnimatedDecoder::Hibernated)
    }

    pub fn approx_bytes(&self) -> usize {
        let bmp = bitmap_bytes(&self.current);
        let compressed = self.bytes.as_ref().map_or(0, |b| b.len());
        let decoder_buf = match &self.decoder {
            AnimatedDecoder::Webp { raw_buf, .. } => raw_buf.capacity() + 4_096,
            AnimatedDecoder::Gif {
                frames: Some(_), ..
            } => 4_096,
            AnimatedDecoder::Gif { frames: None, .. } | AnimatedDecoder::Hibernated => 0,
        };
        bmp.saturating_add(compressed).saturating_add(decoder_buf)
    }

    /// Drops the active decoder (`WebPDecoder` + `raw_buf` or `GifDecoder`) AND the in-RAM
    /// compressed bytes if backed by `disk_cache_path`, keeping only `current: Bitmap`.
    /// Returns the number of bytes freed.
    pub fn hibernate(&mut self) -> usize {
        if self.is_hibernated() {
            return 0;
        }
        let before = self.approx_bytes();
        self.decoder = AnimatedDecoder::Hibernated;
        if let Some(path) = &self.disk_cache_path
            && path.exists()
        {
            self.bytes = None;
        }
        before.saturating_sub(self.approx_bytes())
    }

    fn apply_wake_webp(&mut self, init: DecodedWebpInit, now: Instant) -> isize {
        let before = self.approx_bytes() as isize;
        self.bytes = Some(init.bytes);
        self.width = init.width;
        self.height = init.height;
        self.current = init.current;
        self.next_frame_at = now + init.first_delay;
        self.frame_decodes += 1;
        self.decoder = AnimatedDecoder::Webp {
            decoder: init.decoder,
            raw_buf: init.raw_buf,
            src_width: init.src_width,
            src_height: init.src_height,
            has_alpha: init.has_alpha,
            num_frames: init.num_frames,
            frame_index: 1,
        };
        self.approx_bytes() as isize - before
    }

    fn apply_wake_gif(&mut self, init: DecodedGifInit, now: Instant) -> isize {
        let before = self.approx_bytes() as isize;
        self.bytes = Some(init.bytes);
        self.width = init.width;
        self.height = init.height;
        self.current = init.current;
        self.next_frame_at = now + init.first_delay;
        self.frame_decodes += 1;
        self.decoder = AnimatedDecoder::Gif {
            frames: None,
            frame_index: 1,
        };
        self.approx_bytes() as isize - before
    }

    fn wake_from_memory(&mut self, now: Instant) -> isize {
        if !self.is_hibernated() {
            return 0;
        }
        let Some(bytes) = self.bytes.clone() else {
            return 0;
        };
        let before = self.approx_bytes() as isize;
        match self.format {
            AnimatedFormat::Webp => {
                if let Ok(mut decoder) = WebPDecoder::new(Cursor::new(Arc::clone(&bytes)))
                    && let Some(buf_size) = decoder.output_buffer_size()
                {
                    let (src_width, src_height) = decoder.dimensions();
                    let has_alpha = decoder.has_alpha();
                    let num_frames = decoder.num_frames();
                    let mut raw_buf = vec![0u8; buf_size];
                    if let Ok(delay_ms) = decoder.read_frame(&mut raw_buf) {
                        let rgba = rgb_or_rgba_to_rgba(&raw_buf, src_width, src_height, has_alpha);
                        let (w, h, rgba) =
                            downscale_rgba_if_needed(rgba, src_width, src_height, MAX_ANIMATED_DIM);
                        self.width = w;
                        self.height = h;
                        if let Some(bmp) = Bitmap::from_rgba(w, h, rgba) {
                            self.current = bmp;
                        }
                        self.next_frame_at = now + clamp_delay_ms(u64::from(delay_ms));
                        self.decoder = AnimatedDecoder::Webp {
                            decoder: Box::new(decoder),
                            raw_buf,
                            src_width,
                            src_height,
                            has_alpha,
                            num_frames,
                            frame_index: 1,
                        };
                    }
                }
            }
            AnimatedFormat::Gif => {
                self.next_frame_at = now + Duration::from_millis(MIN_FRAME_DELAY_MS);
                self.decoder = AnimatedDecoder::Gif {
                    frames: None,
                    frame_index: 1,
                };
            }
        }
        self.approx_bytes() as isize - before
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
        let Some(bytes) = self.bytes.clone() else {
            return false;
        };
        match &mut self.decoder {
            AnimatedDecoder::Hibernated => false,
            AnimatedDecoder::Webp {
                decoder,
                raw_buf,
                src_width,
                src_height,
                has_alpha,
                num_frames,
                frame_index,
            } => {
                if *frame_index >= *num_frames {
                    match WebPDecoder::new(Cursor::new(Arc::clone(&bytes))) {
                        Ok(fresh) => {
                            **decoder = fresh;
                            *frame_index = 0;
                        }
                        Err(_) => {
                            self.next_frame_at = now + Duration::from_millis(50);
                            return false;
                        }
                    }
                }
                match decoder.read_frame(raw_buf) {
                    Ok(delay_ms) => {
                        *frame_index += 1;
                        self.frame_decodes += 1;
                        let rgba =
                            rgb_or_rgba_to_rgba(raw_buf, *src_width, *src_height, *has_alpha);
                        let (w, h, rgba) = downscale_rgba_if_needed(
                            rgba,
                            *src_width,
                            *src_height,
                            MAX_ANIMATED_DIM,
                        );
                        self.width = w;
                        self.height = h;
                        if let Some(bmp) = Bitmap::from_rgba(w, h, rgba) {
                            self.current = bmp;
                        }
                        self.next_frame_at = now + clamp_delay_ms(u64::from(delay_ms));
                        true
                    }
                    Err(_) => {
                        if let Ok(fresh) = WebPDecoder::new(Cursor::new(Arc::clone(&bytes))) {
                            **decoder = fresh;
                            *frame_index = 0;
                        }
                        self.next_frame_at = now + Duration::from_millis(50);
                        false
                    }
                }
            }
            AnimatedDecoder::Gif {
                frames,
                frame_index,
            } => {
                if frames.is_none()
                    && let Ok(fresh) = GifDecoder::new(Cursor::new(Arc::clone(&bytes)))
                {
                    let mut iter = fresh.into_frames();
                    // Frame 0 was already decoded on the worker thread; skip to frame 1.
                    let _ = iter.next();
                    *frames = Some(iter);
                }
                let next_frame = match frames.as_mut().and_then(Iterator::next) {
                    Some(Ok(frame)) => Some(frame),
                    _ => {
                        // EOF or decode end -> restart decoder from frame 0 seamlessly.
                        if let Ok(fresh) = GifDecoder::new(Cursor::new(Arc::clone(&bytes))) {
                            let mut iter = fresh.into_frames();
                            let f = match iter.next() {
                                Some(Ok(frame)) => Some(frame),
                                _ => None,
                            };
                            *frames = Some(iter);
                            *frame_index = 0;
                            f
                        } else {
                            None
                        }
                    }
                };
                if let Some(frame) = next_frame {
                    *frame_index += 1;
                    self.frame_decodes += 1;
                    let delay_ms = gif_frame_delay_ms(&frame);
                    let (src_w, src_h) = frame.buffer().dimensions();
                    let (w, h, rgba) = downscale_rgba_if_needed(
                        frame.into_buffer().into_raw(),
                        src_w,
                        src_h,
                        MAX_ANIMATED_DIM,
                    );
                    self.width = w;
                    self.height = h;
                    if let Some(bmp) = Bitmap::from_rgba(w, h, rgba) {
                        self.current = bmp;
                    }
                    self.next_frame_at = now + clamp_delay_ms(delay_ms);
                    true
                } else {
                    self.next_frame_at = now + Duration::from_millis(50);
                    false
                }
            }
        }
    }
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

fn gif_has_multiple_frames(bytes: &[u8]) -> bool {
    let Ok(decoder) = GifDecoder::new(Cursor::new(bytes)) else {
        return false;
    };
    let mut frames = decoder.into_frames();
    frames.next().is_some() && frames.next().is_some()
}

fn rgb_or_rgba_to_rgba(buf: &[u8], width: u32, height: u32, has_alpha: bool) -> Vec<u8> {
    if has_alpha {
        buf.to_vec()
    } else {
        let mut out = Vec::with_capacity(width as usize * height as usize * 4);
        for chunk in buf.chunks_exact(3) {
            out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
        }
        out
    }
}

fn downscale_rgba_if_needed(
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    max_dim: u32,
) -> (u32, u32, Vec<u8>) {
    if width <= max_dim && height <= max_dim {
        return (width, height, rgba);
    }
    let Some(img) = image::RgbaImage::from_raw(width, height, rgba) else {
        return (width, height, Vec::new());
    };
    let scale = (max_dim as f32 / width as f32).min(max_dim as f32 / height as f32);
    let new_w = ((width as f32 * scale).round() as u32).clamp(1, max_dim);
    let new_h = ((height as f32 * scale).round() as u32).clamp(1, max_dim);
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
    decode_image_bytes_with_limit(
        bytes,
        now,
        svg_target_px,
        MAX_PREVIEW_WIDTH,
        MAX_PREVIEW_HEIGHT,
    )
}

fn decode_image_bytes_with_limit(
    bytes: Vec<u8>,
    now: Instant,
    svg_target_px: u32,
    max_w: u32,
    max_h: u32,
) -> Result<DecodedImage, ImagePipelineError> {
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
        if let Ok(Some(anim)) = StreamingAnimatedImage::open(Arc::clone(&shared), now) {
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

struct DecodedWebpInit {
    bytes: Arc<[u8]>,
    disk_cache_path: Option<PathBuf>,
    decoder: Box<WebPDecoder<Cursor<Arc<[u8]>>>>,
    raw_buf: Vec<u8>,
    src_width: u32,
    src_height: u32,
    has_alpha: bool,
    num_frames: u32,
    width: u32,
    height: u32,
    current: Bitmap,
    first_delay: Duration,
}

struct DecodedGifInit {
    bytes: Arc<[u8]>,
    disk_cache_path: Option<PathBuf>,
    width: u32,
    height: u32,
    current: Bitmap,
    first_delay: Duration,
}

enum ImageJobOutput {
    Static { bitmap: Bitmap, aspect_ratio: f32 },
    AnimatedWebp(Box<DecodedWebpInit>),
    AnimatedGif(Box<DecodedGifInit>),
}

enum CompletedJob {
    Image {
        url: String,
        result: Result<ImageJobOutput, String>,
    },
    AnimatedWake {
        url: String,
        result: Result<ImageJobOutput, String>,
    },
    Avatar {
        key: (String, u32),
        result: Result<Bitmap, String>,
    },
}

enum CachedEntry {
    Static {
        bitmap: Bitmap,
        aspect_ratio: f32,
        last_drawn_frame: u64,
    },
    Animated(Box<StreamingAnimatedImage>),
    Failed {
        last_drawn_frame: u64,
    },
}

impl CachedEntry {
    fn approx_bytes(&self) -> usize {
        match self {
            Self::Static { bitmap, .. } => bitmap_bytes(bitmap),
            Self::Animated(anim) => anim.approx_bytes(),
            Self::Failed { .. } => 64,
        }
    }

    fn last_drawn_frame(&self) -> u64 {
        match self {
            Self::Static {
                last_drawn_frame, ..
            }
            | Self::Failed { last_drawn_frame } => *last_drawn_frame,
            Self::Animated(anim) => anim.last_drawn_frame(),
        }
    }
}

struct AvatarEntry {
    bitmap: Option<Bitmap>,
    last_drawn_frame: u64,
}

impl AvatarEntry {
    fn approx_bytes(&self) -> usize {
        self.bitmap.as_ref().map_or(64, bitmap_bytes)
    }
}

/// High-performance async image cache with:
/// - Bounded HTTP + `spawn_blocking` off-thread decode worker pool (ZERO main-thread decoding!)
/// - Downscaling of oversized static & animated bitmaps to display bounds on worker threads
/// - SHA-256 keyed on-disk cache (`config.image_cache_dir`)
/// - Strict byte-budgeted + count-bounded LRU for emotes/badges (32 MiB / 384 entries)
///   AND pre-masked circular avatars (8 MiB / 384 entries), plus off-screen working-set trimming
/// - Streaming animated WebP & GIF playback with 4-frame visibility gating and 90-frame off-screen hibernation
pub struct ImageCache {
    cache_dir: PathBuf,
    client: reqwest::Client,
    semaphore: Arc<Semaphore>,
    tx: mpsc::UnboundedSender<CompletedJob>,
    rx: mpsc::UnboundedReceiver<CompletedJob>,
    entries: HashMap<String, CachedEntry>,
    lru: VecDeque<String>,
    inflight_images: HashSet<String>,
    inflight_wakes: HashSet<String>,
    max_entries: usize,
    max_memory_bytes: usize,
    current_memory_bytes: usize,
    avatars: HashMap<(String, u32), AvatarEntry>,
    avatar_lru: VecDeque<(String, u32)>,
    inflight_avatars: HashSet<(String, u32)>,
    max_avatar_entries: usize,
    max_avatar_bytes: usize,
    current_avatar_bytes: usize,
    current_frame_no: u64,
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
            lru: VecDeque::new(),
            inflight_images: HashSet::new(),
            inflight_wakes: HashSet::new(),
            max_entries: max_entries.max(8),
            max_memory_bytes: max_memory_bytes.max(64 * 1024),
            current_memory_bytes: 0,
            avatars: HashMap::new(),
            avatar_lru: VecDeque::new(),
            inflight_avatars: HashSet::new(),
            max_avatar_entries: max_avatar_entries.max(8),
            max_avatar_bytes: max_avatar_bytes.max(64 * 1024),
            current_avatar_bytes: 0,
            current_frame_no: 0,
            waker: CoalescedWaker::new(),
        }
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

    /// Inserts already-decoded bytes directly into the cache (useful for embedded assets or tests).
    pub fn insert_bytes(
        &mut self,
        url: impl Into<String>,
        bytes: Vec<u8>,
        now: Instant,
    ) -> Result<(), ImagePipelineError> {
        let decoded = decode_image_bytes(bytes, now, 48)?;
        let key = url.into();
        let frame_no = self.current_frame_no;
        let entry = match decoded {
            DecodedImage::Static {
                bitmap,
                aspect_ratio,
            } => CachedEntry::Static {
                bitmap,
                aspect_ratio,
                last_drawn_frame: frame_no,
            },
            DecodedImage::Animated(mut anim) => {
                anim.last_drawn_frame = frame_no;
                CachedEntry::Animated(anim)
            }
        };
        self.insert_entry(key, entry);
        Ok(())
    }

    /// Inserts disk-backed bytes (writing to `disk_cache_path` first so off-screen hibernation
    /// can release compressed bytes from RAM).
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
                self.insert_entry(key, CachedEntry::Animated(Box::new(anim)));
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
                CompletedJob::Image { url, result } => {
                    self.inflight_images.remove(&url);
                    let frame_no = self.current_frame_no;
                    match result {
                        Ok(ImageJobOutput::Static {
                            bitmap,
                            aspect_ratio,
                        }) => {
                            self.insert_entry(
                                url,
                                CachedEntry::Static {
                                    bitmap,
                                    aspect_ratio,
                                    last_drawn_frame: frame_no,
                                },
                            );
                            count += 1;
                        }
                        Ok(ImageJobOutput::AnimatedWebp(init)) => {
                            let mut anim = StreamingAnimatedImage::from_worker_webp(*init, now);
                            anim.last_drawn_frame = frame_no;
                            self.insert_entry(url, CachedEntry::Animated(Box::new(anim)));
                            count += 1;
                        }
                        Ok(ImageJobOutput::AnimatedGif(init)) => {
                            let mut anim = StreamingAnimatedImage::from_worker_gif(*init, now);
                            anim.last_drawn_frame = frame_no;
                            self.insert_entry(url, CachedEntry::Animated(Box::new(anim)));
                            count += 1;
                        }
                        Err(_) => {
                            self.insert_entry(
                                url,
                                CachedEntry::Failed {
                                    last_drawn_frame: frame_no,
                                },
                            );
                        }
                    }
                }
                CompletedJob::AnimatedWake { url, result } => {
                    self.inflight_wakes.remove(&url);
                    if let Ok(output) = result
                        && let Some(CachedEntry::Animated(anim)) = self.entries.get_mut(&url)
                    {
                        let delta = match output {
                            ImageJobOutput::AnimatedWebp(init) => anim.apply_wake_webp(*init, now),
                            ImageJobOutput::AnimatedGif(init) => anim.apply_wake_gif(*init, now),
                            ImageJobOutput::Static { .. } => 0,
                        };
                        if delta >= 0 {
                            self.current_memory_bytes =
                                self.current_memory_bytes.saturating_add(delta as usize);
                        } else {
                            self.current_memory_bytes =
                                self.current_memory_bytes.saturating_sub((-delta) as usize);
                        }
                        self.evict_images_to_budget(Some(&url));
                        count += 1;
                    }
                }
                CompletedJob::Avatar { key, result } => {
                    self.inflight_avatars.remove(&key);
                    match result {
                        Ok(bmp) => {
                            self.insert_avatar(key, Some(bmp));
                            count += 1;
                        }
                        Err(_) => {
                            self.insert_avatar(key, None);
                        }
                    }
                }
            }
        }
        count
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

    pub fn get_or_request_with_limit(
        &mut self,
        url: &str,
        limit: ImageSizeLimit,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        self.current_frame_no = self.current_frame_no.max(current_frame_no);
        let mut wake_disk_path: Option<PathBuf> = None;
        let mut wake_delta: isize = 0;

        if let Some(entry) = self.entries.get_mut(url) {
            let prev_frame = entry.last_drawn_frame();
            let out = match entry {
                CachedEntry::Static {
                    bitmap,
                    aspect_ratio,
                    last_drawn_frame,
                } => {
                    *last_drawn_frame = current_frame_no;
                    Some((bitmap.clone(), *aspect_ratio))
                }
                CachedEntry::Animated(anim) => {
                    let aspect = anim.aspect_ratio();
                    let bmp = anim.current_bitmap(current_frame_no).clone();
                    if anim.is_hibernated() {
                        if anim.bytes.is_some() {
                            wake_delta = anim.wake_from_memory(Instant::now());
                        } else if let Some(path) = &anim.disk_cache_path {
                            wake_disk_path = Some(path.clone());
                        }
                    }
                    Some((bmp, aspect))
                }
                CachedEntry::Failed { last_drawn_frame } => {
                    *last_drawn_frame = current_frame_no;
                    None
                }
            };
            if wake_delta > 0 {
                self.current_memory_bytes = self
                    .current_memory_bytes
                    .saturating_add(wake_delta as usize);
            }
            if prev_frame == 0 || prev_frame.saturating_add(16) < current_frame_no {
                self.touch_entry(url);
            }
            if let (Some(path), Some(handle)) = (wake_disk_path, runtime) {
                self.schedule_animated_wake(url, path, handle);
            }
            return out;
        }

        // Synchronously decode embedded `kick-badge://*` role/gift SVGs so Kick role badges
        // render on frame 1 with zero network round-trips.
        if url.starts_with("kick-badge://") {
            if let Some(svg) = kick_badge_svg(url)
                && let Ok(bitmap) = rasterize_color_svg(svg, 36, 36)
            {
                self.insert_entry(
                    url.to_string(),
                    CachedEntry::Static {
                        bitmap: bitmap.clone(),
                        aspect_ratio: 1.0,
                        last_drawn_frame: current_frame_no,
                    },
                );
                return Some((bitmap, 1.0));
            }
            self.insert_entry(
                url.to_string(),
                CachedEntry::Failed {
                    last_drawn_frame: current_frame_no,
                },
            );
            return None;
        }

        if let Some(handle) = runtime {
            self.schedule_image_fetch(url, limit, handle);
        }
        None
    }

    /// Retrieves a pre-masked circular avatar bitmap cached by `(url, diameter_px)`,
    /// or schedules a background fetch + downscale + circular mask if missing.
    pub fn get_or_request_avatar(
        &mut self,
        url: &str,
        diameter_px: u32,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<Bitmap> {
        let d = diameter_px.clamp(8, 512);
        let key = (url.to_string(), d);
        let frame_no = self.current_frame_no;
        if let Some(entry) = self.avatars.get_mut(&key) {
            let prev_frame = entry.last_drawn_frame;
            entry.last_drawn_frame = frame_no;
            let bmp = entry.bitmap.clone();
            if prev_frame == 0 || prev_frame.saturating_add(16) < frame_no {
                self.touch_avatar(&key);
            }
            return bmp;
        }
        if let Some(handle) = runtime {
            self.schedule_avatar_fetch(key, handle);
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

            let mut evicted_keys = HashSet::new();
            for (_, key) in candidates {
                if self.current_memory_bytes <= target_image_bytes {
                    break;
                }
                if let Some(evicted) = self.entries.remove(&key) {
                    let bytes = evicted.approx_bytes();
                    self.current_memory_bytes = self.current_memory_bytes.saturating_sub(bytes);
                    freed = freed.saturating_add(bytes);
                    evicted_keys.insert(key);
                }
            }
            if !evicted_keys.is_empty() {
                self.lru.retain(|k| !evicted_keys.contains(k));
            }
        }

        if self.current_avatar_bytes > target_avatar_bytes {
            let mut candidates: Vec<(u64, (String, u32))> = self
                .avatars
                .iter()
                .filter(|(_, v)| v.last_drawn_frame.saturating_add(stale_frames) < now_frame)
                .map(|(k, v)| (v.last_drawn_frame, k.clone()))
                .collect();
            candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

            let mut evicted_keys = HashSet::new();
            for (_, key) in candidates {
                if self.current_avatar_bytes <= target_avatar_bytes {
                    break;
                }
                if let Some(evicted) = self.avatars.remove(&key) {
                    let bytes = evicted.approx_bytes();
                    self.current_avatar_bytes = self.current_avatar_bytes.saturating_sub(bytes);
                    freed = freed.saturating_add(bytes);
                    evicted_keys.insert(key);
                }
            }
            if !evicted_keys.is_empty() {
                self.avatar_lru.retain(|k| !evicted_keys.contains(k));
            }
        }

        freed
    }

    /// Advances all visible animated WebP/GIF decoders whose `last_drawn_frame` is within
    /// 4 frames of `current_frame_no`, coalescing nearly-due staggered emotes (within
    /// `ANIMATION_COALESCE_WINDOW`) whenever at least one emote is due so multiple emotes lock in
    /// phase instead of waking the UI thread a few milliseconds apart. Hibernates any animated
    /// decoder not drawn within the last 90 frames (`ANIMATION_HIBERNATE_FRAMES`).
    pub fn advance_animations(&mut self, now: Instant, current_frame_no: u64) -> Option<Duration> {
        let mut earliest: Option<Duration> = None;
        let mut freed_total = 0usize;
        let mut any_due = false;

        for entry in self.entries.values_mut() {
            if let CachedEntry::Animated(anim) = entry {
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

        let lookahead = if any_due {
            ANIMATION_COALESCE_WINDOW
        } else {
            Duration::ZERO
        };

        for entry in self.entries.values_mut() {
            if let CachedEntry::Animated(anim) = entry {
                if anim.is_hibernated() || !anim.is_recently_drawn(current_frame_no) {
                    continue;
                }
                if any_due {
                    anim.advance_with_lookahead(now, current_frame_no, lookahead);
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
        for entry in self.entries.values() {
            if let CachedEntry::Animated(anim) = entry {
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
            Some(CachedEntry::Animated(anim)) => Some(anim.frame_decodes()),
            _ => None,
        }
    }

    pub fn is_animated_hibernated(&self, url: &str) -> Option<bool> {
        match self.entries.get(url) {
            Some(CachedEntry::Animated(anim)) => Some(anim.is_hibernated()),
            _ => None,
        }
    }

    pub fn stats(&self) -> (usize, usize, usize) {
        (
            self.entries.len(),
            self.avatars.len(),
            self.inflight_images.len() + self.inflight_avatars.len() + self.inflight_wakes.len(),
        )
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
            let _ = tx.send(CompletedJob::Image {
                url: url_owned,
                result,
            });
            waker.wake();
        });
    }

    fn schedule_animated_wake(
        &mut self,
        url: &str,
        disk_path: PathBuf,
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
                    decode_job_output(bytes, ImageSizeLimit::Emote, Some(disk_path))
                })
                .await
                .unwrap_or_else(|e| Err(format!("wake join error: {e}"))),
                Ok(_) => Err("empty disk cache file".to_string()),
                Err(e) => Err(format!("disk read failed: {e}")),
            };
            let _ = tx.send(CompletedJob::AnimatedWake {
                url: url_owned,
                result,
            });
            waker.wake();
        });
    }

    fn schedule_avatar_fetch(&mut self, key: (String, u32), handle: &tokio::runtime::Handle) {
        if self.inflight_avatars.contains(&key) || !is_http_or_https(&key.0) {
            return;
        }
        self.inflight_avatars.insert(key.clone());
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
            let (url, diameter) = (key.0.clone(), key.1);
            let fetched = fetch_or_read_disk(&client, &cache_dir, &url).await;
            let result = match fetched {
                Ok(bytes) => tokio::task::spawn_blocking(move || {
                    make_circular_avatar_bitmap(&bytes, diameter).map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(format!("avatar join error: {e}"))),
                Err(err) => Err(err),
            };
            let _ = tx.send(CompletedJob::Avatar { key, result });
            waker.wake();
        });
    }

    fn touch_entry(&mut self, key: &str) {
        if let Some(pos) = self.lru.iter().position(|k| k == key) {
            self.lru.remove(pos);
        }
        self.lru.push_back(key.to_string());
    }

    fn evict_images_to_budget(&mut self, protected_key: Option<&str>) {
        let mut attempts = self.lru.len();
        while self.entries.len() > 1
            && (self.entries.len() > self.max_entries
                || self.current_memory_bytes > self.max_memory_bytes)
            && attempts > 0
        {
            attempts -= 1;
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if protected_key == Some(oldest.as_str()) {
                self.lru.push_back(oldest);
                continue;
            }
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
            self.touch_entry(&key);
        } else {
            self.current_memory_bytes = self.current_memory_bytes.saturating_add(new_bytes);
            self.lru.push_back(key.clone());
        }
        self.evict_images_to_budget(Some(&key));
    }

    fn touch_avatar(&mut self, key: &(String, u32)) {
        if let Some(pos) = self.avatar_lru.iter().position(|k| k == key) {
            self.avatar_lru.remove(pos);
        }
        self.avatar_lru.push_back(key.clone());
    }

    fn insert_avatar(&mut self, key: (String, u32), value: Option<Bitmap>) {
        let entry = AvatarEntry {
            bitmap: value,
            last_drawn_frame: self.current_frame_no,
        };
        let new_bytes = entry.approx_bytes();
        if let Some(prev) = self.avatars.insert(key.clone(), entry) {
            let prev_bytes = prev.approx_bytes();
            self.current_avatar_bytes = self
                .current_avatar_bytes
                .saturating_sub(prev_bytes)
                .saturating_add(new_bytes);
            self.touch_avatar(&key);
        } else {
            self.current_avatar_bytes = self.current_avatar_bytes.saturating_add(new_bytes);
            self.avatar_lru.push_back(key.clone());
        }

        let mut attempts = self.avatar_lru.len();
        while self.avatars.len() > 1
            && (self.avatars.len() > self.max_avatar_entries
                || self.current_avatar_bytes > self.max_avatar_bytes)
            && attempts > 0
        {
            attempts -= 1;
            let Some(oldest) = self.avatar_lru.pop_front() else {
                break;
            };
            if oldest == key {
                self.avatar_lru.push_back(oldest);
                continue;
            }
            if let Some(evicted) = self.avatars.remove(&oldest) {
                let evicted_bytes = evicted.approx_bytes();
                self.current_avatar_bytes = self.current_avatar_bytes.saturating_sub(evicted_bytes);
            }
        }
    }
}

fn decode_job_output(
    bytes: Vec<u8>,
    limit: ImageSizeLimit,
    disk_cache_path: Option<PathBuf>,
) -> Result<ImageJobOutput, String> {
    if is_webp(&bytes) {
        let shared: Arc<[u8]> = Arc::from(bytes);
        if let Ok(mut decoder) = WebPDecoder::new(Cursor::new(Arc::clone(&shared))) {
            let num_frames = decoder.num_frames();
            if decoder.is_animated() && num_frames > 1 {
                let (src_width, src_height) = decoder.dimensions();
                let has_alpha = decoder.has_alpha();
                if let Some(buf_size) = decoder.output_buffer_size() {
                    let mut raw_buf = vec![0u8; buf_size];
                    if let Ok(delay_ms) = decoder.read_frame(&mut raw_buf) {
                        let rgba = rgb_or_rgba_to_rgba(&raw_buf, src_width, src_height, has_alpha);
                        let (width, height, rgba) =
                            downscale_rgba_if_needed(rgba, src_width, src_height, MAX_ANIMATED_DIM);
                        if let Some(current) = Bitmap::from_rgba(width, height, rgba) {
                            return Ok(ImageJobOutput::AnimatedWebp(Box::new(DecodedWebpInit {
                                bytes: shared,
                                disk_cache_path,
                                decoder: Box::new(decoder),
                                raw_buf,
                                src_width,
                                src_height,
                                has_alpha,
                                num_frames,
                                width,
                                height,
                                current,
                                first_delay: clamp_delay_ms(u64::from(delay_ms)),
                            })));
                        }
                    }
                }
            }
        }
        let (max_w, max_h) = limit.max_dimensions();
        if let Ok(bmp) = Bitmap::from_webp(&shared) {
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

    if is_gif(&bytes) {
        let shared: Arc<[u8]> = Arc::from(bytes);
        if gif_has_multiple_frames(&shared)
            && let Ok(decoder) = GifDecoder::new(Cursor::new(Arc::clone(&shared)))
        {
            let mut frames = decoder.into_frames();
            if let Some(Ok(first)) = frames.next() {
                let (src_width, src_height) = first.buffer().dimensions();
                let delay_ms = gif_frame_delay_ms(&first);
                let (width, height, rgba) = downscale_rgba_if_needed(
                    first.into_buffer().into_raw(),
                    src_width,
                    src_height,
                    MAX_ANIMATED_DIM,
                );
                if let Some(current) = Bitmap::from_rgba(width, height, rgba) {
                    return Ok(ImageJobOutput::AnimatedGif(Box::new(DecodedGifInit {
                        bytes: shared,
                        disk_cache_path,
                        width,
                        height,
                        current,
                        first_delay: clamp_delay_ms(delay_ms),
                    })));
                }
            }
        }
        let (max_w, max_h) = limit.max_dimensions();
        let dyn_img = image::load_from_memory(&shared).map_err(|e| e.to_string())?;
        let (bitmap, aspect_ratio) =
            downscale_dynamic_image_if_needed(dyn_img, max_w, max_h).map_err(|e| e.to_string())?;
        return Ok(ImageJobOutput::Static {
            bitmap,
            aspect_ratio,
        });
    }

    let (max_w, max_h) = limit.max_dimensions();
    match decode_image_bytes_with_limit(bytes, Instant::now(), limit.svg_target_px(), max_w, max_h)
        .map_err(|e| e.to_string())?
    {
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
