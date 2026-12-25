use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use cpui::{Bitmap, Waker};
use image::AnimationDecoder;
use image::codecs::gif::{GifDecoder, GifEncoder};
use image::imageops::FilterType;
use image_webp::WebPDecoder;
use sha2::{Digest, Sha256};
use tokio::sync::{Semaphore, mpsc};

use crate::assets::rasterize_color_svg;

pub const MIN_FRAME_DELAY_MS: u64 = 20;
pub const MAX_FRAME_DELAY_MS: u64 = 2_000;
pub const ANIMATION_VISIBILITY_WINDOW_FRAMES: u64 = 4;
const MAX_IMAGE_DOWNLOAD_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_MAX_MEMORY_ENTRIES: usize = 1_024;
const DEFAULT_MAX_AVATAR_ENTRIES: usize = 1_024;
const DEFAULT_WORKER_CONCURRENCY: usize = 8;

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
        has_alpha: bool,
        num_frames: u32,
        frame_index: u32,
    },
    Gif {
        frames: image::Frames<'static>,
        frame_index: u32,
    },
}

/// Memory-efficient streaming animated WebP / GIF decoder that keeps only compressed bytes
/// (`Arc<[u8]>`) and the single currently displayed `cpui::Bitmap` in RAM.
pub struct StreamingAnimatedImage {
    bytes: Arc<[u8]>,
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
        let bytes: Arc<[u8]> = bytes.into();
        if is_webp(&bytes) {
            return Self::open_webp(bytes, now);
        }
        if is_gif(&bytes) {
            return Self::open_gif(bytes, now);
        }
        Ok(None)
    }

    fn open_webp(bytes: Arc<[u8]>, now: Instant) -> Result<Option<Self>, ImagePipelineError> {
        let mut decoder = WebPDecoder::new(Cursor::new(Arc::clone(&bytes)))
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let num_frames = decoder.num_frames();
        if !decoder.is_animated() || num_frames <= 1 {
            return Ok(None);
        }
        let (width, height) = decoder.dimensions();
        let has_alpha = decoder.has_alpha();
        let buf_size = decoder
            .output_buffer_size()
            .ok_or_else(|| ImagePipelineError::Decode("webp dimensions overflow".to_string()))?;
        let mut raw_buf = vec![0u8; buf_size];
        let delay_ms = decoder
            .read_frame(&mut raw_buf)
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let rgba = rgb_or_rgba_to_rgba(&raw_buf, width, height, has_alpha);
        let current = Bitmap::from_rgba(width, height, rgba)
            .ok_or_else(|| ImagePipelineError::Decode("invalid webp frame buffer".to_string()))?;
        let delay = clamp_delay_ms(u64::from(delay_ms));
        Ok(Some(Self {
            bytes,
            width,
            height,
            current,
            next_frame_at: now + delay,
            last_drawn_frame: 0,
            frame_decodes: 1,
            decoder: AnimatedDecoder::Webp {
                decoder: Box::new(decoder),
                raw_buf,
                has_alpha,
                num_frames,
                frame_index: 1,
            },
        }))
    }

    fn open_gif(bytes: Arc<[u8]>, now: Instant) -> Result<Option<Self>, ImagePipelineError> {
        let decoder = GifDecoder::new(Cursor::new(Arc::clone(&bytes)))
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let mut frames = decoder.into_frames();
        let first = match frames.next() {
            Some(Ok(frame)) => frame,
            Some(Err(e)) => return Err(ImagePipelineError::Decode(e.to_string())),
            None => return Err(ImagePipelineError::Decode("empty gif".to_string())),
        };
        let (width, height) = first.buffer().dimensions();
        let delay_ms = gif_frame_delay_ms(&first);
        let current = Bitmap::from_rgba(width, height, first.into_buffer().into_raw())
            .ok_or_else(|| ImagePipelineError::Decode("invalid gif frame buffer".to_string()))?;

        // Peek lazily: check if there's at least a second frame by decoding on demand;
        // GIFs with 1 frame are rare, so we check `is_multiframe_gif_fast` first.
        if !gif_has_multiple_frames(&bytes) {
            return Ok(None);
        }

        Ok(Some(Self {
            bytes,
            width,
            height,
            current,
            next_frame_at: now + clamp_delay_ms(delay_ms),
            last_drawn_frame: 0,
            frame_decodes: 1,
            decoder: AnimatedDecoder::Gif {
                frames,
                frame_index: 1,
            },
        }))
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
        if !self.is_recently_drawn(current_frame_no) || now < self.next_frame_at {
            return false;
        }
        match &mut self.decoder {
            AnimatedDecoder::Webp {
                decoder,
                raw_buf,
                has_alpha,
                num_frames,
                frame_index,
            } => {
                if *frame_index >= *num_frames {
                    match WebPDecoder::new(Cursor::new(Arc::clone(&self.bytes))) {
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
                            rgb_or_rgba_to_rgba(raw_buf, self.width, self.height, *has_alpha);
                        if let Some(bmp) = Bitmap::from_rgba(self.width, self.height, rgba) {
                            self.current = bmp;
                        }
                        self.next_frame_at = now + clamp_delay_ms(u64::from(delay_ms));
                        true
                    }
                    Err(_) => {
                        if let Ok(fresh) = WebPDecoder::new(Cursor::new(Arc::clone(&self.bytes))) {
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
                let next_frame = match frames.next() {
                    Some(Ok(frame)) => Some(frame),
                    _ => {
                        // EOF or decode end -> restart decoder from frame 0 seamlessly.
                        if let Ok(fresh) = GifDecoder::new(Cursor::new(Arc::clone(&self.bytes))) {
                            *frames = fresh.into_frames();
                            *frame_index = 0;
                            match frames.next() {
                                Some(Ok(frame)) => Some(frame),
                                _ => None,
                            }
                        } else {
                            None
                        }
                    }
                };
                if let Some(frame) = next_frame {
                    *frame_index += 1;
                    self.frame_decodes += 1;
                    let delay_ms = gif_frame_delay_ms(&frame);
                    let (w, h) = frame.buffer().dimensions();
                    if let Some(bmp) = Bitmap::from_rgba(w, h, frame.into_buffer().into_raw()) {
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
        // Single-frame WebP or GIF fallback to static decode.
        if is_webp(&shared)
            && let Ok(bmp) = Bitmap::from_webp(&shared)
        {
            let (w, h) = bmp.size();
            let aspect = if h == 0 {
                1.0
            } else {
                (w as f32 / h as f32).clamp(0.1, 10.0)
            };
            return Ok(DecodedImage::Static {
                bitmap: bmp,
                aspect_ratio: aspect,
            });
        }
        let dyn_img = image::load_from_memory(&shared)
            .map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
        let rgba = dyn_img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let aspect = if h == 0 {
            1.0
        } else {
            (w as f32 / h as f32).clamp(0.1, 10.0)
        };
        let bmp = Bitmap::from_rgba(w, h, rgba.into_raw())
            .ok_or_else(|| ImagePipelineError::Decode("invalid rgba size".to_string()))?;
        return Ok(DecodedImage::Static {
            bitmap: bmp,
            aspect_ratio: aspect,
        });
    }

    // Fast path for PNG & JPEG via cpui built-ins, falling back to `image` crate.
    if let Ok(bmp) = Bitmap::from_png(&bytes) {
        let (w, h) = bmp.size();
        let aspect = if h == 0 {
            1.0
        } else {
            (w as f32 / h as f32).clamp(0.1, 10.0)
        };
        return Ok(DecodedImage::Static {
            bitmap: bmp,
            aspect_ratio: aspect,
        });
    }
    if let Ok(bmp) = Bitmap::from_jpeg(&bytes) {
        let (w, h) = bmp.size();
        let aspect = if h == 0 {
            1.0
        } else {
            (w as f32 / h as f32).clamp(0.1, 10.0)
        };
        return Ok(DecodedImage::Static {
            bitmap: bmp,
            aspect_ratio: aspect,
        });
    }
    let dyn_img =
        image::load_from_memory(&bytes).map_err(|e| ImagePipelineError::Decode(e.to_string()))?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let aspect = if h == 0 {
        1.0
    } else {
        (w as f32 / h as f32).clamp(0.1, 10.0)
    };
    let bmp = Bitmap::from_rgba(w, h, rgba.into_raw())
        .ok_or_else(|| ImagePipelineError::Decode("invalid rgba size".to_string()))?;
    Ok(DecodedImage::Static {
        bitmap: bmp,
        aspect_ratio: aspect,
    })
}

pub enum DecodedImage {
    Static { bitmap: Bitmap, aspect_ratio: f32 },
    Animated(Box<StreamingAnimatedImage>),
}

enum ImageJobOutput {
    Static { bitmap: Bitmap, aspect_ratio: f32 },
    AnimatedBytes(Arc<[u8]>),
}

enum CompletedJob {
    Image {
        url: String,
        result: Result<ImageJobOutput, String>,
    },
    Avatar {
        key: (String, u32),
        result: Result<Bitmap, String>,
    },
}

enum CachedEntry {
    Static { bitmap: Bitmap, aspect_ratio: f32 },
    Animated(Box<StreamingAnimatedImage>),
    Failed,
}

/// High-performance async image cache with:
/// - Bounded HTTP worker pool (`reqwest`)
/// - SHA-256 keyed on-disk cache (`config.image_cache_dir`)
/// - Bounded in-memory LRU for emotes/badges AND pre-masked circular avatars
/// - Streaming animated WebP & GIF playback with 4-frame visibility gating
pub struct ImageCache {
    cache_dir: PathBuf,
    client: reqwest::Client,
    semaphore: Arc<Semaphore>,
    tx: mpsc::UnboundedSender<CompletedJob>,
    rx: mpsc::UnboundedReceiver<CompletedJob>,
    entries: HashMap<String, CachedEntry>,
    lru: VecDeque<String>,
    inflight_images: HashSet<String>,
    max_entries: usize,
    avatars: HashMap<(String, u32), Option<Bitmap>>,
    avatar_lru: VecDeque<(String, u32)>,
    inflight_avatars: HashSet<(String, u32)>,
    max_avatar_entries: usize,
    waker: Arc<StdMutex<Option<Waker>>>,
}

impl ImageCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self::with_options(
            cache_dir,
            DEFAULT_MAX_MEMORY_ENTRIES,
            DEFAULT_MAX_AVATAR_ENTRIES,
            DEFAULT_WORKER_CONCURRENCY,
        )
    }

    pub fn with_options(
        cache_dir: PathBuf,
        max_entries: usize,
        max_avatar_entries: usize,
        worker_concurrency: usize,
    ) -> Self {
        let _ = std::fs::create_dir_all(&cache_dir);
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("TwirChat-CPUI/0.1")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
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
            max_entries: max_entries.max(32),
            avatars: HashMap::new(),
            avatar_lru: VecDeque::new(),
            inflight_avatars: HashSet::new(),
            max_avatar_entries: max_avatar_entries.max(32),
            waker: Arc::new(StdMutex::new(None)),
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        if let Ok(mut guard) = self.waker.lock() {
            *guard = Some(waker);
        }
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
        let entry = match decoded {
            DecodedImage::Static {
                bitmap,
                aspect_ratio,
            } => CachedEntry::Static {
                bitmap,
                aspect_ratio,
            },
            DecodedImage::Animated(anim) => CachedEntry::Animated(anim),
        };
        self.insert_entry(key, entry);
        Ok(())
    }

    /// Drains all completed background download/decode results into the in-memory LRU.
    /// Returns the number of newly available images.
    pub fn poll_completed(&mut self) -> usize {
        let mut count = 0;
        while let Ok(job) = self.rx.try_recv() {
            match job {
                CompletedJob::Image { url, result } => {
                    self.inflight_images.remove(&url);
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
                                },
                            );
                            count += 1;
                        }
                        Ok(ImageJobOutput::AnimatedBytes(bytes)) => {
                            match StreamingAnimatedImage::open(bytes, Instant::now()) {
                                Ok(Some(anim)) => {
                                    self.insert_entry(url, CachedEntry::Animated(Box::new(anim)));
                                    count += 1;
                                }
                                _ => {
                                    self.insert_entry(url, CachedEntry::Failed);
                                }
                            }
                        }
                        Err(_) => {
                            self.insert_entry(url, CachedEntry::Failed);
                        }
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

    /// Retrieves a cached emote/badge bitmap (marking animated images as drawn on `current_frame_no`),
    /// or schedules a background fetch + disk-cache lookup on the Tokio runtime if not yet cached.
    pub fn get_or_request(
        &mut self,
        url: &str,
        current_frame_no: u64,
        runtime: Option<&tokio::runtime::Handle>,
    ) -> Option<(Bitmap, f32)> {
        if let Some(entry) = self.entries.get_mut(url) {
            let out = match entry {
                CachedEntry::Static {
                    bitmap,
                    aspect_ratio,
                } => Some((bitmap.clone(), *aspect_ratio)),
                CachedEntry::Animated(anim) => {
                    let aspect = anim.aspect_ratio();
                    let bmp = anim.current_bitmap(current_frame_no).clone();
                    Some((bmp, aspect))
                }
                CachedEntry::Failed => None,
            };
            self.touch_entry(url);
            return out;
        }

        if let Some(handle) = runtime {
            self.schedule_image_fetch(url, handle);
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
        if let Some(entry) = self.avatars.get(&key).cloned() {
            self.touch_avatar(&key);
            return entry;
        }
        if let Some(handle) = runtime {
            self.schedule_avatar_fetch(key, handle);
        }
        None
    }

    /// Advances all visible animated WebP/GIF decoders whose `last_drawn_frame` is within
    /// 4 frames of `current_frame_no`. Returns the earliest `Duration` until the next visible
    /// animation frame is due, or `None` if no animated images are currently visible.
    pub fn advance_animations(&mut self, now: Instant, current_frame_no: u64) -> Option<Duration> {
        let mut earliest: Option<Duration> = None;
        for entry in self.entries.values_mut() {
            if let CachedEntry::Animated(anim) = entry {
                if !anim.is_recently_drawn(current_frame_no) {
                    continue;
                }
                anim.advance(now, current_frame_no);
                let remaining = anim.next_frame_at().saturating_duration_since(now);
                earliest = Some(match earliest {
                    Some(prev) => prev.min(remaining),
                    None => remaining,
                });
            }
        }
        earliest
    }

    /// Computes the earliest repaint delay across currently visible animated images without
    /// advancing frames. Returns `None` when idle (no visible animated images).
    pub fn next_due_repaint_delay(&self, now: Instant, current_frame_no: u64) -> Option<Duration> {
        let mut earliest: Option<Duration> = None;
        for entry in self.entries.values() {
            if let CachedEntry::Animated(anim) = entry {
                if !anim.is_recently_drawn(current_frame_no) {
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

    pub fn stats(&self) -> (usize, usize, usize) {
        (
            self.entries.len(),
            self.avatars.len(),
            self.inflight_images.len() + self.inflight_avatars.len(),
        )
    }

    fn schedule_image_fetch(&mut self, url: &str, handle: &tokio::runtime::Handle) {
        if self.inflight_images.contains(url) || !is_http_or_https(url) {
            return;
        }
        self.inflight_images.insert(url.to_string());
        let url_owned = url.to_string();
        let client = self.client.clone();
        let cache_dir = self.cache_dir.clone();
        let sem = Arc::clone(&self.semaphore);
        let tx = self.tx.clone();
        let waker = Arc::clone(&self.waker);

        handle.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let result = fetch_or_read_disk(&client, &cache_dir, &url_owned)
                .await
                .and_then(decode_job_output);
            let _ = tx.send(CompletedJob::Image {
                url: url_owned,
                result,
            });
            if let Ok(guard) = waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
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
        let waker = Arc::clone(&self.waker);

        handle.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let (url, diameter) = (key.0.clone(), key.1);
            let result = fetch_or_read_disk(&client, &cache_dir, &url)
                .await
                .and_then(|bytes| {
                    make_circular_avatar_bitmap(&bytes, diameter).map_err(|e| e.to_string())
                });
            let _ = tx.send(CompletedJob::Avatar { key, result });
            if let Ok(guard) = waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        });
    }

    fn touch_entry(&mut self, key: &str) {
        if let Some(pos) = self.lru.iter().position(|k| k == key) {
            self.lru.remove(pos);
        }
        self.lru.push_back(key.to_string());
    }

    fn insert_entry(&mut self, key: String, entry: CachedEntry) {
        if self.entries.contains_key(&key) {
            self.entries.insert(key.clone(), entry);
            self.touch_entry(&key);
            return;
        }
        while self.entries.len() >= self.max_entries {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.entries.insert(key.clone(), entry);
        self.lru.push_back(key);
    }

    fn touch_avatar(&mut self, key: &(String, u32)) {
        if let Some(pos) = self.avatar_lru.iter().position(|k| k == key) {
            self.avatar_lru.remove(pos);
        }
        self.avatar_lru.push_back(key.clone());
    }

    fn insert_avatar(&mut self, key: (String, u32), value: Option<Bitmap>) {
        if self.avatars.contains_key(&key) {
            self.avatars.insert(key.clone(), value);
            self.touch_avatar(&key);
            return;
        }
        while self.avatars.len() >= self.max_avatar_entries {
            let Some(oldest) = self.avatar_lru.pop_front() else {
                break;
            };
            self.avatars.remove(&oldest);
        }
        self.avatars.insert(key.clone(), value);
        self.avatar_lru.push_back(key);
    }
}

fn decode_job_output(bytes: Vec<u8>) -> Result<ImageJobOutput, String> {
    if is_webp(&bytes) {
        if let Ok(dec) = WebPDecoder::new(Cursor::new(bytes.as_slice()))
            && dec.is_animated()
            && dec.num_frames() > 1
        {
            return Ok(ImageJobOutput::AnimatedBytes(Arc::from(bytes)));
        }
    } else if is_gif(&bytes) && gif_has_multiple_frames(&bytes) {
        return Ok(ImageJobOutput::AnimatedBytes(Arc::from(bytes)));
    }
    match decode_image_bytes(bytes, Instant::now(), 48).map_err(|e| e.to_string())? {
        DecodedImage::Static {
            bitmap,
            aspect_ratio,
        } => Ok(ImageJobOutput::Static {
            bitmap,
            aspect_ratio,
        }),
        DecodedImage::Animated(anim) => Ok(ImageJobOutput::AnimatedBytes(anim.bytes)),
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
