use std::collections::{HashMap, VecDeque};
use std::f32::consts::PI;
use std::sync::{Mutex, OnceLock, PoisonError};

use ab_glyph::{Font, FontArc, FontVec, PxScale, ScaleFont, point};
use cpui::Bitmap;
use resvg::usvg::fontdb::{Database, Family, Query, Stretch, Style, Weight};
use serde::{Deserialize, Serialize};

use crate::assets::{INTER_VARIABLE_TTF, MANROPE_VARIABLE_TTF};
use crate::theme::color::hex_channels_rgba;

pub const PAINT_GLYPH_HORIZONTAL_PADDING: f32 = 8.0;
pub const PAINT_GLYPH_VERTICAL_PADDING: f32 = 4.0;
pub const MAX_PAINT_LAYERS: usize = 16;
pub const MAX_PAINT_SHADOWS: usize = 8;
pub const MAX_PAINT_SHADOW_BLUR: f32 = 30.0;
const DEFAULT_PAINT_CACHE_CAPACITY: usize = 256;
const DEFAULT_PAINT_CACHE_MAX_BYTES: usize = 6 * 1024 * 1024;
const MAX_LAYER_IMAGES_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone)]
struct ResolvedPaintFont {
    font: FontArc,
    is_true_bold: bool,
}

static INTER_FONT_ARC: OnceLock<Result<FontArc, String>> = OnceLock::new();
static MANROPE_FONT_ARC: OnceLock<Result<FontArc, String>> = OnceLock::new();
static SYSTEM_FONT_DB: OnceLock<Database> = OnceLock::new();
static RESOLVED_SYSTEM_FONTS: OnceLock<Mutex<HashMap<String, Option<ResolvedPaintFont>>>> =
    OnceLock::new();

fn load_inter_font() -> Result<FontArc, PaintError> {
    INTER_FONT_ARC
        .get_or_init(|| FontArc::try_from_slice(INTER_VARIABLE_TTF).map_err(|e| e.to_string()))
        .clone()
        .map_err(PaintError::FontParse)
}

fn load_manrope_font() -> Result<FontArc, PaintError> {
    MANROPE_FONT_ARC
        .get_or_init(|| FontArc::try_from_slice(MANROPE_VARIABLE_TTF).map_err(|e| e.to_string()))
        .clone()
        .map_err(PaintError::FontParse)
}

fn system_font_db() -> &'static Database {
    SYSTEM_FONT_DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}

fn query_system_bold_font(family_name: &str) -> Option<ResolvedPaintFont> {
    let db = system_font_db();
    let family = if family_name.eq_ignore_ascii_case("system") {
        Family::SansSerif
    } else {
        Family::Name(family_name)
    };
    let id = db.query(&Query {
        families: &[family],
        weight: Weight::BOLD,
        stretch: Stretch::Normal,
        style: Style::Normal,
    })?;
    let face = db.face(id)?;
    let is_true_bold = face.weight.0 >= 600;
    let font = db
        .with_face_data(id, |data, face_index| {
            FontVec::try_from_vec_and_index(data.to_vec(), face_index)
                .ok()
                .map(FontArc::new)
        })
        .flatten()?;
    Some(ResolvedPaintFont { font, is_true_bold })
}

fn resolve_paint_font(font_family: &str) -> Result<ResolvedPaintFont, PaintError> {
    let trimmed = font_family.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("inter")
        || trimmed.eq_ignore_ascii_case("inherit")
        || trimmed.eq_ignore_ascii_case("default")
    {
        return Ok(ResolvedPaintFont {
            font: load_inter_font()?,
            is_true_bold: false,
        });
    }
    if trimmed.eq_ignore_ascii_case("manrope") {
        return Ok(ResolvedPaintFont {
            font: load_manrope_font()?,
            is_true_bold: false,
        });
    }

    let key = trimmed.to_ascii_lowercase();
    let cache = RESOLVED_SYSTEM_FONTS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .cloned()
    {
        return match cached {
            Some(resolved) => Ok(resolved),
            None => Ok(ResolvedPaintFont {
                font: load_inter_font()?,
                is_true_bold: false,
            }),
        };
    }

    let queried = query_system_bold_font(trimmed);
    cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key, queried.clone());

    match queried {
        Some(resolved) => Ok(resolved),
        None => Ok(ResolvedPaintFont {
            font: load_inter_font()?,
            is_true_bold: false,
        }),
    }
}

fn bitmap_bytes(bmp: &Bitmap) -> usize {
    let (w, h) = bmp.size();
    (w as usize).saturating_mul(h as usize).saturating_mul(4)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaintStop {
    pub at: f32,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum CosmeticPaintLayer {
    Color {
        color: String,
        #[serde(default = "default_opacity")]
        opacity: f32,
    },
    Linear {
        angle: f32,
        #[serde(default)]
        repeating: bool,
        stops: Vec<PaintStop>,
        #[serde(default = "default_opacity")]
        opacity: f32,
    },
    Radial {
        shape: String,
        #[serde(default)]
        repeating: bool,
        stops: Vec<PaintStop>,
        #[serde(default = "default_opacity")]
        opacity: f32,
    },
    Image {
        #[serde(rename = "imageUrl")]
        image_url: String,
        #[serde(default = "default_opacity")]
        opacity: f32,
    },
}

const fn default_opacity() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaintShadow {
    pub color: String,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CosmeticPaint {
    pub id: String,
    pub name: String,
    pub layers: Vec<CosmeticPaintLayer>,
    #[serde(default)]
    pub shadows: Vec<PaintShadow>,
}

#[derive(Debug, Clone)]
pub struct PaintedTextBitmap {
    pub bitmap: Bitmap,
    pub logical_w: f32,
    pub logical_h: f32,
    pub pad_x: f32,
    pub pad_y: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PaintCacheKey {
    text: String,
    paint_id: String,
    font_family: String,
    font_size_tenths: u32,
    scale_hundredths: u32,
}

impl PaintCacheKey {
    fn matches(
        &self,
        text: &str,
        paint_id: &str,
        font_family: &str,
        font_size_tenths: u32,
        scale_hundredths: u32,
    ) -> bool {
        self.font_size_tenths == font_size_tenths
            && self.scale_hundredths == scale_hundredths
            && self.text == text
            && self.paint_id == paint_id
            && self.font_family.eq_ignore_ascii_case(font_family)
    }
}

/// Zero-allocation deterministic 64-bit FNV-1a hash over borrowed paint cache key components,
/// folding ASCII case on `font_family` in-place.
fn compute_paint_key_hash(
    text: &str,
    paint_id: &str,
    font_family: &str,
    font_size_tenths: u32,
    scale_hundredths: u32,
) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut h = FNV_OFFSET;
    let mix = |h: &mut u64, byte: u8| {
        *h ^= u64::from(byte);
        *h = h.wrapping_mul(FNV_PRIME);
    };
    for &b in text.as_bytes() {
        mix(&mut h, b);
    }
    mix(&mut h, 0xff);
    for &b in paint_id.as_bytes() {
        mix(&mut h, b);
    }
    mix(&mut h, 0xff);
    for &b in font_family.as_bytes() {
        mix(&mut h, b.to_ascii_lowercase());
    }
    mix(&mut h, 0xff);
    for b in font_size_tenths.to_le_bytes() {
        mix(&mut h, b);
    }
    for b in scale_hundredths.to_le_bytes() {
        mix(&mut h, b);
    }
    h
}

#[derive(Debug, thiserror::Error)]
pub enum PaintError {
    #[error("failed to parse embedded font: {0}")]
    FontParse(String),
    #[error("empty text cannot be rasterized")]
    EmptyText,
    #[error("failed to construct painted bitmap")]
    BitmapBuild,
}

struct PaintCacheEntry {
    key: PaintCacheKey,
    painted: PaintedTextBitmap,
    last_drawn_frame: u64,
    last_used_seq: u64,
}

enum PaintBucket {
    Single(Box<PaintCacheEntry>),
    Multi(Vec<PaintCacheEntry>),
}

impl PaintBucket {
    fn find_mut(
        &mut self,
        text: &str,
        paint_id: &str,
        font_family: &str,
        font_size_tenths: u32,
        scale_hundredths: u32,
    ) -> Option<&mut PaintCacheEntry> {
        match self {
            Self::Single(entry) => entry
                .key
                .matches(
                    text,
                    paint_id,
                    font_family,
                    font_size_tenths,
                    scale_hundredths,
                )
                .then_some(entry.as_mut()),
            Self::Multi(list) => list.iter_mut().find(|e| {
                e.key.matches(
                    text,
                    paint_id,
                    font_family,
                    font_size_tenths,
                    scale_hundredths,
                )
            }),
        }
    }

    fn iter(&self) -> &[PaintCacheEntry] {
        match self {
            Self::Single(entry) => std::slice::from_ref(entry.as_ref()),
            Self::Multi(list) => list.as_slice(),
        }
    }
}

pub struct PaintCache {
    capacity: usize,
    max_bytes: usize,
    current_bytes: usize,
    current_frame_no: u64,
    use_seq: u64,
    entry_count: usize,
    entries: HashMap<u64, PaintBucket>,
    layer_images: HashMap<String, Bitmap>,
    layer_images_order: VecDeque<String>,
    layer_images_bytes: usize,
    inter_font: Option<FontArc>,
    manrope_font: Option<FontArc>,
}

impl Default for PaintCache {
    fn default() -> Self {
        Self::new(DEFAULT_PAINT_CACHE_CAPACITY)
    }
}

impl PaintCache {
    pub fn new(capacity: usize) -> Self {
        Self::with_byte_budget(capacity, DEFAULT_PAINT_CACHE_MAX_BYTES)
    }

    pub fn with_byte_budget(capacity: usize, max_bytes: usize) -> Self {
        Self {
            capacity: capacity.max(16),
            max_bytes: max_bytes.max(64 * 1024),
            current_bytes: 0,
            current_frame_no: 0,
            use_seq: 0,
            entry_count: 0,
            entries: HashMap::new(),
            layer_images: HashMap::new(),
            layer_images_order: VecDeque::new(),
            layer_images_bytes: 0,
            inter_font: load_inter_font().ok(),
            manrope_font: load_manrope_font().ok(),
        }
    }

    pub fn set_frame_no(&mut self, frame_no: u64) {
        self.current_frame_no = frame_no;
    }

    pub fn advance_frame(&mut self) {
        self.current_frame_no = self.current_frame_no.saturating_add(1);
    }

    pub fn len(&self) -> usize {
        self.entry_count
    }

    pub fn is_empty(&self) -> bool {
        self.entry_count == 0
    }

    pub fn memory_bytes(&self) -> usize {
        self.current_bytes
    }

    pub fn layer_images_bytes(&self) -> usize {
        self.layer_images_bytes
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.entry_count = 0;
        self.current_bytes = 0;
    }

    /// Registers a pre-decoded bitmap for `CosmeticPaintLayer::Image` URLs so rasterization
    /// can composite image layers without blocking on network I/O, bounded to 2 MiB.
    pub fn register_layer_image(&mut self, image_url: impl Into<String>, bitmap: Bitmap) {
        let key = image_url.into();
        let entry_bytes = bitmap_bytes(&bitmap);
        if let Some(prev) = self.layer_images.insert(key.clone(), bitmap) {
            self.layer_images_bytes = self
                .layer_images_bytes
                .saturating_sub(bitmap_bytes(&prev))
                .saturating_add(entry_bytes);
            if let Some(pos) = self.layer_images_order.iter().position(|k| k == &key) {
                self.layer_images_order.remove(pos);
            }
            self.layer_images_order.push_back(key.clone());
        } else {
            self.layer_images_bytes = self.layer_images_bytes.saturating_add(entry_bytes);
            self.layer_images_order.push_back(key.clone());
        }
        while self.layer_images.len() > 1
            && (self.layer_images.len() > 128 || self.layer_images_bytes > MAX_LAYER_IMAGES_BYTES)
        {
            let Some(oldest) = self.layer_images_order.pop_front() else {
                break;
            };
            if oldest == key {
                self.layer_images_order.push_back(oldest);
                break;
            }
            if let Some(evicted) = self.layer_images.remove(&oldest) {
                self.layer_images_bytes = self
                    .layer_images_bytes
                    .saturating_sub(bitmap_bytes(&evicted));
            }
        }
    }

    fn font_for_family(&self, font_family: &str) -> Result<ResolvedPaintFont, PaintError> {
        let trimmed = font_family.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("inter")
            || trimmed.eq_ignore_ascii_case("inherit")
            || trimmed.eq_ignore_ascii_case("default")
        {
            let font = match &self.inter_font {
                Some(f) => f.clone(),
                None => load_inter_font()?,
            };
            return Ok(ResolvedPaintFont {
                font,
                is_true_bold: false,
            });
        }
        if trimmed.eq_ignore_ascii_case("manrope") {
            let font = match &self.manrope_font {
                Some(f) => f.clone(),
                None => load_manrope_font()?,
            };
            return Ok(ResolvedPaintFont {
                font,
                is_true_bold: false,
            });
        }
        resolve_paint_font(trimmed)
    }

    /// Returns whether `font_family` resolves to a native Bold (weight >= 600) system font face
    /// rather than falling back to the embedded regular variable font with faux-bold.
    pub fn resolves_true_bold(&self, font_family: &str) -> bool {
        self.font_for_family(font_family)
            .is_ok_and(|resolved| resolved.is_true_bold)
    }

    pub fn get_or_render(
        &mut self,
        text: &str,
        paint: &CosmeticPaint,
        font_family: &str,
        font_size: f32,
        scale_factor: f32,
    ) -> Result<PaintedTextBitmap, PaintError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(PaintError::EmptyText);
        }
        let font_size = font_size.clamp(6.0, 128.0);
        let scale_factor = scale_factor.clamp(0.5, 4.0);
        let font_size_tenths = (font_size * 10.0).round() as u32;
        let scale_hundredths = (scale_factor * 100.0).round() as u32;
        let hash = compute_paint_key_hash(
            trimmed,
            &paint.id,
            font_family,
            font_size_tenths,
            scale_hundredths,
        );

        let frame_no = self.current_frame_no;
        let next_seq = self.use_seq.wrapping_add(1);
        if let Some(bucket) = self.entries.get_mut(&hash)
            && let Some(hit) = bucket.find_mut(
                trimmed,
                &paint.id,
                font_family,
                font_size_tenths,
                scale_hundredths,
            )
        {
            self.use_seq = next_seq;
            hit.last_drawn_frame = frame_no;
            hit.last_used_seq = next_seq;
            return Ok(hit.painted.clone());
        }

        let resolved = self.font_for_family(font_family)?;
        let rendered = rasterize_painted_text_with_font(
            trimmed,
            paint,
            &resolved.font,
            resolved.is_true_bold,
            font_size,
            scale_factor,
            &self.layer_images,
        )?;
        let key = PaintCacheKey {
            text: trimmed.to_string(),
            paint_id: paint.id.clone(),
            font_family: font_family.to_ascii_lowercase(),
            font_size_tenths,
            scale_hundredths,
        };
        self.insert(hash, key, rendered.clone());
        Ok(rendered)
    }

    /// Evicts stale off-screen painted username bitmaps (oldest `last_drawn_frame` first) whose
    /// `last_drawn_frame + stale_frames < current_frame_no` until `memory_bytes <= target_bytes`.
    pub fn trim_offscreen(
        &mut self,
        current_frame_no: u64,
        stale_frames: u64,
        target_bytes: usize,
    ) -> usize {
        self.current_frame_no = self.current_frame_no.max(current_frame_no);
        let now_frame = self.current_frame_no;
        if self.current_bytes <= target_bytes {
            return 0;
        }
        let mut candidates: Vec<(u64, u64, PaintCacheKey)> = Vec::new();
        for (&hash, bucket) in &self.entries {
            for entry in bucket.iter() {
                if entry.last_drawn_frame.saturating_add(stale_frames) < now_frame {
                    candidates.push((entry.last_drawn_frame, hash, entry.key.clone()));
                }
            }
        }
        candidates.sort_unstable_by_key(|(last, _, _)| *last);

        let mut freed = 0usize;
        for (_, hash, key) in candidates {
            if self.current_bytes <= target_bytes {
                break;
            }
            if let Some(bytes) = self.remove_key(hash, &key) {
                freed = freed.saturating_add(bytes);
            }
        }
        freed
    }

    fn remove_key(&mut self, hash: u64, key: &PaintCacheKey) -> Option<usize> {
        let (removed_bytes, remove_bucket) = match self.entries.get_mut(&hash)? {
            PaintBucket::Single(entry) => {
                if &entry.key != key {
                    return None;
                }
                (bitmap_bytes(&entry.painted.bitmap), true)
            }
            PaintBucket::Multi(list) => {
                let pos = list.iter().position(|e| &e.key == key)?;
                let evicted = list.swap_remove(pos);
                (bitmap_bytes(&evicted.painted.bitmap), list.is_empty())
            }
        };
        if remove_bucket {
            self.entries.remove(&hash);
        }
        self.entry_count = self.entry_count.saturating_sub(1);
        self.current_bytes = self.current_bytes.saturating_sub(removed_bytes);
        Some(removed_bytes)
    }

    fn insert(&mut self, hash: u64, key: PaintCacheKey, value: PaintedTextBitmap) {
        self.use_seq = self.use_seq.wrapping_add(1);
        let seq = self.use_seq;
        let entry_bytes = bitmap_bytes(&value.bitmap);
        let entry = PaintCacheEntry {
            key: key.clone(),
            painted: value,
            last_drawn_frame: self.current_frame_no,
            last_used_seq: seq,
        };
        match self.entries.get_mut(&hash) {
            None => {
                self.entries
                    .insert(hash, PaintBucket::Single(Box::new(entry)));
                self.entry_count += 1;
                self.current_bytes = self.current_bytes.saturating_add(entry_bytes);
            }
            Some(PaintBucket::Single(existing)) => {
                if existing.key == key {
                    let prev_bytes = bitmap_bytes(&existing.painted.bitmap);
                    **existing = entry;
                    self.current_bytes = self
                        .current_bytes
                        .saturating_sub(prev_bytes)
                        .saturating_add(entry_bytes);
                } else {
                    let Some(PaintBucket::Single(first)) = self.entries.remove(&hash) else {
                        return;
                    };
                    self.entries
                        .insert(hash, PaintBucket::Multi(vec![*first, entry]));
                    self.entry_count += 1;
                    self.current_bytes = self.current_bytes.saturating_add(entry_bytes);
                }
            }
            Some(PaintBucket::Multi(list)) => {
                if let Some(existing) = list.iter_mut().find(|e| e.key == key) {
                    let prev_bytes = bitmap_bytes(&existing.painted.bitmap);
                    *existing = entry;
                    self.current_bytes = self
                        .current_bytes
                        .saturating_sub(prev_bytes)
                        .saturating_add(entry_bytes);
                } else {
                    list.push(entry);
                    self.entry_count += 1;
                    self.current_bytes = self.current_bytes.saturating_add(entry_bytes);
                }
            }
        }

        while self.entry_count > 1
            && (self.entry_count > self.capacity || self.current_bytes > self.max_bytes)
        {
            let mut victim: Option<(u64, u64, PaintCacheKey)> = None;
            for (&h, bucket) in &self.entries {
                for e in bucket.iter() {
                    if h == hash && e.key == key {
                        continue;
                    }
                    if victim
                        .as_ref()
                        .is_none_or(|(best, _, _)| e.last_used_seq < *best)
                    {
                        victim = Some((e.last_used_seq, h, e.key.clone()));
                    }
                }
            }
            let Some((_, vh, vkey)) = victim else {
                break;
            };
            if self.remove_key(vh, &vkey).is_none() {
                break;
            }
        }
    }
}

fn parse_rgba_f32(hex: &str) -> [f32; 4] {
    match hex_channels_rgba(hex) {
        Some([r, g, b, a]) => [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            f32::from(a) / 255.0,
        ],
        None => [1.0, 1.0, 1.0, 1.0],
    }
}

/// Samples a gradient stop list at parameter `t` using premultiplied sRGB interpolation,
/// matching CSS/7TV paint color interpolation.
fn sample_stops(stops: &[PaintStop], raw_t: f32, repeating: bool) -> [f32; 4] {
    if stops.is_empty() {
        return [1.0, 1.0, 1.0, 0.0];
    }
    if stops.len() == 1 {
        return parse_rgba_f32(&stops[0].color);
    }
    let first_at = stops[0].at.clamp(0.0, 1.0);
    let last_at = stops[stops.len() - 1].at.clamp(0.0, 1.0);
    let t = if repeating {
        let span = last_at - first_at;
        if span <= 1e-5 {
            return parse_rgba_f32(&stops[stops.len() - 1].color);
        }
        let shifted = (raw_t - first_at).rem_euclid(span);
        first_at + shifted
    } else {
        raw_t.clamp(0.0, 1.0)
    };

    if t <= first_at {
        return parse_rgba_f32(&stops[0].color);
    }
    if t >= last_at {
        return parse_rgba_f32(&stops[stops.len() - 1].color);
    }

    for pair in stops.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        let a_at = a.at.clamp(0.0, 1.0);
        let b_at = b.at.clamp(a_at, 1.0);
        if t <= b_at {
            let ca = parse_rgba_f32(&a.color);
            let cb = parse_rgba_f32(&b.color);
            let denom = b_at - a_at;
            let frac = if denom <= 1e-6 {
                1.0
            } else {
                ((t - a_at) / denom).clamp(0.0, 1.0)
            };
            // Premultiplied interpolation preserves transparent transitions cleanly.
            let pa = [ca[0] * ca[3], ca[1] * ca[3], ca[2] * ca[3], ca[3]];
            let pb = [cb[0] * cb[3], cb[1] * cb[3], cb[2] * cb[3], cb[3]];
            let pm_r = pa[0] + (pb[0] - pa[0]) * frac;
            let pm_g = pa[1] + (pb[1] - pa[1]) * frac;
            let pm_b = pa[2] + (pb[2] - pa[2]) * frac;
            let out_a = pa[3] + (pb[3] - pa[3]) * frac;
            if out_a <= 1e-6 {
                return [0.0, 0.0, 0.0, 0.0];
            }
            return [
                (pm_r / out_a).clamp(0.0, 1.0),
                (pm_g / out_a).clamp(0.0, 1.0),
                (pm_b / out_a).clamp(0.0, 1.0),
                out_a.clamp(0.0, 1.0),
            ];
        }
    }

    parse_rgba_f32(&stops[stops.len() - 1].color)
}

/// Premultiplied Porter-Duff `source-over` onto `[r, g, b, a]` (premultiplied buffer).
#[inline]
fn blend_premul_over(dst: &mut [f32; 4], src_straight: [f32; 4], extra_alpha: f32) {
    let sa = (src_straight[3] * extra_alpha).clamp(0.0, 1.0);
    if sa <= 0.0 {
        return;
    }
    let inv = 1.0 - sa;
    dst[0] = src_straight[0] * sa + dst[0] * inv;
    dst[1] = src_straight[1] * sa + dst[1] * inv;
    dst[2] = src_straight[2] * sa + dst[2] * inv;
    dst[3] = sa + dst[3] * inv;
}

/// Separable Gaussian blur for an `f32` alpha channel (`sigma` in physical pixels).
fn gaussian_blur_alpha(src: &[f32], width: usize, height: usize, sigma: f32) -> Vec<f32> {
    if sigma < 0.25 || width == 0 || height == 0 {
        return src.to_vec();
    }
    let radius = (sigma * 2.5).ceil() as usize;
    let radius = radius.clamp(1, 64);
    let mut kernel = Vec::with_capacity(radius * 2 + 1);
    let two_sigma_sq = 2.0 * sigma * sigma;
    let mut sum = 0.0f32;
    for i in -(radius as isize)..=(radius as isize) {
        let v = (-(i as f32 * i as f32) / two_sigma_sq).exp();
        kernel.push(v);
        sum += v;
    }
    for k in &mut kernel {
        *k /= sum;
    }

    let mut temp = vec![0.0f32; width * height];
    // Horizontal pass
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let mut acc = 0.0f32;
            for (ki, &weight) in kernel.iter().enumerate() {
                let offset = ki as isize - radius as isize;
                let sx = x as isize + offset;
                if sx >= 0 && (sx as usize) < width {
                    acc += src[row + sx as usize] * weight;
                }
            }
            temp[row + x] = acc;
        }
    }

    let mut out = vec![0.0f32; width * height];
    // Vertical pass
    for y in 0..height {
        for x in 0..width {
            let mut acc = 0.0f32;
            for (ki, &weight) in kernel.iter().enumerate() {
                let offset = ki as isize - radius as isize;
                let sy = y as isize + offset;
                if sy >= 0 && (sy as usize) < height {
                    acc += temp[sy as usize * width + x] * weight;
                }
            }
            out[y * width + x] = acc.clamp(0.0, 1.0);
        }
    }
    out
}

fn sample_bitmap_cover(bmp: &Bitmap, u: f32, v: f32, box_w: f32, box_h: f32) -> [f32; 4] {
    let (iw, ih) = bmp.size();
    if iw == 0 || ih == 0 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    // `preserveAspectRatio="xMinYMin slice"` (cover) matching GPUIX paintNameSvg.
    let scale = (box_w / iw as f32).max(box_h / ih as f32).max(1e-5);
    let sx = ((u * box_w) / scale).floor().clamp(0.0, (iw - 1) as f32) as usize;
    let sy = ((v * box_h) / scale).floor().clamp(0.0, (ih - 1) as f32) as usize;
    let idx = (sy * iw as usize + sx) * 4;
    let rgba = bmp.rgba();
    if idx + 3 >= rgba.len() {
        return [0.0, 0.0, 0.0, 0.0];
    }
    [
        f32::from(rgba[idx]) / 255.0,
        f32::from(rgba[idx + 1]) / 255.0,
        f32::from(rgba[idx + 2]) / 255.0,
        f32::from(rgba[idx + 3]) / 255.0,
    ]
}

/// Rasterizes `text` with a 7TV `CosmeticPaint` into a physical-pixel `cpui::Bitmap` with
/// `PAINT_GLYPH_HORIZONTAL_PADDING` (8px) and `PAINT_GLYPH_VERTICAL_PADDING` (4px) logical
/// padding for shadows.
pub fn rasterize_painted_text(
    text: &str,
    paint: &CosmeticPaint,
    font_family: &str,
    font_size: f32,
    scale_factor: f32,
    layer_images: &HashMap<String, Bitmap>,
) -> Result<PaintedTextBitmap, PaintError> {
    let resolved = resolve_paint_font(font_family)?;
    rasterize_painted_text_with_font(
        text,
        paint,
        &resolved.font,
        resolved.is_true_bold,
        font_size,
        scale_factor,
        layer_images,
    )
}

fn rasterize_painted_text_with_font(
    text: &str,
    paint: &CosmeticPaint,
    font: &FontArc,
    is_true_bold: bool,
    font_size: f32,
    scale_factor: f32,
    layer_images: &HashMap<String, Bitmap>,
) -> Result<PaintedTextBitmap, PaintError> {
    let clean: String = text.trim().chars().take(120).collect();
    if clean.is_empty() {
        return Err(PaintError::EmptyText);
    }

    let px_size = font_size * scale_factor;
    let units_per_em = font.units_per_em().unwrap_or(2048.0);
    let ab_px = px_size * (font.height_unscaled() / units_per_em);
    let ab_scale = PxScale::from(ab_px);
    let scaled = font.as_scaled(ab_scale);

    let pad_x_px = (PAINT_GLYPH_HORIZONTAL_PADDING * scale_factor).round();
    let pad_y_px = (PAINT_GLYPH_VERTICAL_PADDING * scale_factor).round();
    let ascent = scaled.ascent();
    let descent = scaled.descent();
    let line_height = (ascent - descent).max(px_size);

    // Native Bold system fonts render crisp single-pass outlines; embedded variable TTFs where
    // ab_glyph reads the default weight-400 outline use a subtle faux-bold double-stamp.
    let bold_shift = if is_true_bold {
        0.0
    } else {
        (0.55 * scale_factor).max(0.5)
    };

    let mut cursor_x = 0.0f32;
    let mut prev_id = None;
    let mut positioned = Vec::with_capacity(clean.len());
    for ch in clean.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(prev) = prev_id {
            cursor_x += scaled.kern(prev, gid);
        }
        positioned.push(
            gid.with_scale_and_position(ab_scale, point(pad_x_px + cursor_x, pad_y_px + ascent)),
        );
        cursor_x += scaled.h_advance(gid) + bold_shift * 0.45;
        prev_id = Some(gid);
    }

    let text_w_px = cursor_x.max(px_size * 0.5).ceil();
    let text_h_px = line_height.ceil();
    let width = ((text_w_px + pad_x_px * 2.0).ceil() as usize).clamp(1, 4096);
    let height = ((text_h_px + pad_y_px * 2.0).ceil() as usize).clamp(1, 512);

    // Rasterize glyph alpha coverage mask (single-pass for native Bold, double-stamp otherwise).
    let mut glyph_mask = vec![0.0f32; width * height];
    let faux_passes = [0.0f32, bold_shift];
    let passes: &[f32] = if is_true_bold {
        &[0.0f32]
    } else {
        &faux_passes
    };
    for shift in passes {
        for g in &positioned {
            let mut shifted = g.clone();
            shifted.position.x += shift;
            if let Some(outlined) = scaled.outline_glyph(shifted) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let px = bounds.min.x.floor() as isize + gx as isize;
                    let py = bounds.min.y.floor() as isize + gy as isize;
                    if px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < height {
                        let idx = py as usize * width + px as usize;
                        // Screen-combine coverage cleanly for faux-bold stroke thickening.
                        let existing = glyph_mask[idx];
                        let added = cov.clamp(0.0, 1.0);
                        glyph_mask[idx] = (existing + added * (1.0 - existing * 0.5)).min(1.0);
                    }
                });
            }
        }
    }

    // Premultiplied RGBA composition buffer.
    let mut canvas = vec![[0.0f32; 4]; width * height];

    // 1. Render shadows underneath (reverse order so shadow[0] paints on top, matching CSS/SVG).
    for shadow in paint.shadows.iter().take(MAX_PAINT_SHADOWS).rev() {
        let color = parse_rgba_f32(&shadow.color);
        let blur_sigma = (shadow.blur.clamp(0.0, MAX_PAINT_SHADOW_BLUR) * scale_factor) * 0.5;
        let blurred = gaussian_blur_alpha(&glyph_mask, width, height, blur_sigma);
        let ox = (shadow.offset_x * scale_factor).round() as isize;
        let oy = (shadow.offset_y * scale_factor).round() as isize;

        for y in 0..height {
            let sy = y as isize - oy;
            if sy < 0 || (sy as usize) >= height {
                continue;
            }
            for x in 0..width {
                let sx = x as isize - ox;
                if sx < 0 || (sx as usize) >= width {
                    continue;
                }
                let alpha = blurred[sy as usize * width + sx as usize];
                if alpha > 0.0 {
                    blend_premul_over(&mut canvas[y * width + x], color, alpha);
                }
            }
        }
    }

    // 2. Composite paint layers clipped to glyph alpha mask.
    let box_x = pad_x_px;
    let box_y = pad_y_px;
    let box_w = text_w_px.max(1.0);
    let box_h = text_h_px.max(1.0);
    let center_x = box_x + box_w * 0.5;
    let center_y = box_y + box_h * 0.5;

    let mut fg_buf = vec![[0.0f32; 4]; width * height];
    for layer in paint.layers.iter().take(MAX_PAINT_LAYERS) {
        match layer {
            CosmeticPaintLayer::Color { color, opacity } => {
                let rgba = parse_rgba_f32(color);
                let op = opacity.clamp(0.0, 1.0);
                for (dst, &mask) in fg_buf.iter_mut().zip(glyph_mask.iter()) {
                    if mask > 0.0 {
                        blend_premul_over(dst, rgba, op);
                    }
                }
            }
            CosmeticPaintLayer::Linear {
                angle,
                repeating,
                stops,
                opacity,
            } => {
                if stops.is_empty() {
                    continue;
                }
                let op = opacity.clamp(0.0, 1.0);
                let radians = (angle.rem_euclid(360.0)) * PI / 180.0;
                let dx = radians.sin();
                let dy = -radians.cos();
                let length = ((box_w * dx).abs() + (box_h * dy).abs()).max(1e-5);
                for y in 0..height {
                    let py = y as f32 + 0.5;
                    for x in 0..width {
                        let idx = y * width + x;
                        if glyph_mask[idx] <= 0.0 {
                            continue;
                        }
                        let px = x as f32 + 0.5;
                        let proj = (px - center_x) * dx + (py - center_y) * dy;
                        let t = proj / length + 0.5;
                        let rgba = sample_stops(stops, t, *repeating);
                        blend_premul_over(&mut fg_buf[idx], rgba, op);
                    }
                }
            }
            CosmeticPaintLayer::Radial {
                shape,
                repeating,
                stops,
                opacity,
            } => {
                if stops.is_empty() {
                    continue;
                }
                let op = opacity.clamp(0.0, 1.0);
                let is_ellipse = shape.eq_ignore_ascii_case("ellipse");
                let circle_radius = (box_w.hypot(box_h) * 0.5).max(1e-5);
                let rx = (box_w / std::f32::consts::SQRT_2).max(1e-5);
                let ry = (box_h / std::f32::consts::SQRT_2).max(1e-5);
                for y in 0..height {
                    let py = y as f32 + 0.5;
                    for x in 0..width {
                        let idx = y * width + x;
                        if glyph_mask[idx] <= 0.0 {
                            continue;
                        }
                        let px = x as f32 + 0.5;
                        let t = if is_ellipse {
                            ((px - center_x) / rx).hypot((py - center_y) / ry)
                        } else {
                            (px - center_x).hypot(py - center_y) / circle_radius
                        };
                        let rgba = sample_stops(stops, t, *repeating);
                        blend_premul_over(&mut fg_buf[idx], rgba, op);
                    }
                }
            }
            CosmeticPaintLayer::Image { image_url, opacity } => {
                let Some(bmp) = layer_images.get(image_url) else {
                    continue;
                };
                let op = opacity.clamp(0.0, 1.0);
                for y in 0..height {
                    let v = ((y as f32 + 0.5 - box_y) / box_h).clamp(0.0, 1.0);
                    for x in 0..width {
                        let idx = y * width + x;
                        if glyph_mask[idx] <= 0.0 {
                            continue;
                        }
                        let u = ((x as f32 + 0.5 - box_x) / box_w).clamp(0.0, 1.0);
                        let rgba = sample_bitmap_cover(bmp, u, v, box_w, box_h);
                        blend_premul_over(&mut fg_buf[idx], rgba, op);
                    }
                }
            }
        }
    }

    // Clip composed foreground layers by glyph_mask and blend over shadows.
    for (idx, &mask) in glyph_mask.iter().enumerate() {
        if mask <= 0.0 {
            continue;
        }
        let fg = fg_buf[idx];
        let a = (fg[3] * mask).clamp(0.0, 1.0);
        if a <= 0.0 {
            continue;
        }
        let inv = 1.0 - a;
        let dst = &mut canvas[idx];
        dst[0] = fg[0] * mask + dst[0] * inv;
        dst[1] = fg[1] * mask + dst[1] * inv;
        dst[2] = fg[2] * mask + dst[2] * inv;
        dst[3] = a + dst[3] * inv;
    }

    // Convert premultiplied f32 canvas to straight-alpha u8 RGBA for `cpui::Bitmap`.
    let mut rgba_out = vec![0u8; width * height * 4];
    for (dst_px, pm) in rgba_out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(canvas.iter())
    {
        let a = pm[3].clamp(0.0, 1.0);
        if a <= 1e-5 {
            continue;
        }
        dst_px[0] = ((pm[0] / a).clamp(0.0, 1.0) * 255.0).round() as u8;
        dst_px[1] = ((pm[1] / a).clamp(0.0, 1.0) * 255.0).round() as u8;
        dst_px[2] = ((pm[2] / a).clamp(0.0, 1.0) * 255.0).round() as u8;
        dst_px[3] = (a * 255.0).round() as u8;
    }

    let bitmap =
        Bitmap::from_rgba(width as u32, height as u32, rgba_out).ok_or(PaintError::BitmapBuild)?;
    Ok(PaintedTextBitmap {
        bitmap,
        logical_w: width as f32 / scale_factor,
        logical_h: height as f32 / scale_factor,
        pad_x: PAINT_GLYPH_HORIZONTAL_PADDING,
        pad_y: PAINT_GLYPH_VERTICAL_PADDING,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_paint() -> CosmeticPaint {
        CosmeticPaint {
            id: "test-paint".to_string(),
            name: "Test Paint".to_string(),
            layers: vec![CosmeticPaintLayer::Linear {
                angle: 90.0,
                repeating: false,
                stops: vec![
                    PaintStop {
                        at: 0.0,
                        color: "#ff5555".to_string(),
                    },
                    PaintStop {
                        at: 1.0,
                        color: "#55aaff".to_string(),
                    },
                ],
                opacity: 1.0,
            }],
            shadows: Vec::new(),
        }
    }

    #[test]
    fn paint_cache_resolves_system_bold_or_falls_back_gracefully() {
        let mut cache = PaintCache::default();
        let paint = sample_paint();

        // Check Segoe UI Variable Static Text if installed on the host; always rasterizes cleanly.
        let segoe = "Segoe UI Variable Static Text";
        let host_has_segoe_bold = system_font_db()
            .query(&Query {
                families: &[Family::Name(segoe)],
                weight: Weight::BOLD,
                stretch: Stretch::Normal,
                style: Style::Normal,
            })
            .and_then(|id| system_font_db().face(id))
            .is_some_and(|face| face.weight.0 >= 600);
        assert_eq!(cache.resolves_true_bold(segoe), host_has_segoe_bold);

        let segoe_bmp = cache
            .get_or_render("Satont", &paint, segoe, 14.0, 1.0)
            .expect("Segoe paint rasterization should succeed");
        let (sw, sh) = segoe_bmp.bitmap.size();
        assert!(sw > 0 && sh > 0);
        assert!(
            segoe_bmp
                .bitmap
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[3] > 0)
        );

        // Unknown family falls back cleanly to embedded InterVariable (faux-bold path).
        let missing = "__TwirChatNonExistentFontFamily__";
        assert!(!cache.resolves_true_bold(missing));
        let fallback_bmp = cache
            .get_or_render("Satont", &paint, missing, 14.0, 1.0)
            .expect("fallback paint rasterization should succeed");
        let (fw, fh) = fallback_bmp.bitmap.size();
        assert!(fw > 0 && fh > 0);
        assert!(
            fallback_bmp
                .bitmap
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[3] > 0)
        );
    }
}
