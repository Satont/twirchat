pub mod fonts;
pub mod icons_svg;

use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use cpui::{Bitmap, Color};
use resvg::usvg;
use serde::Deserialize;
use tiny_skia::{Pixmap, Transform};

pub use fonts::{INTER_VARIABLE_TTF, MANROPE_VARIABLE_TTF, build_font_set};
pub use icons_svg::UiIcon;

use crate::domain::BotCommandSource;
use crate::model::DonationProvider;
use crate::model::EmoteProvider;
use crate::theme::color::color_to_rgba_u32;

pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../../assets/icon.png");
pub const SEVENTV_LOGO_PNG: &[u8] = include_bytes!("../../../../assets/7tv_logo.png");
pub const BTTV_LOGO_PNG: &[u8] = include_bytes!("../../../../assets/betterttv_logo.png");
pub const FFZ_LOGO_PNG: &[u8] = include_bytes!("../../../../assets/ffz_logo.png");

const DONATION_BRAND_MARKS_JSON: &str =
    include_str!("../../../../assets/donation-brand-marks.json");
const BOT_BRAND_MARKS_JSON: &str = include_str!("../../../../assets/bot-brand-marks.json");
const KICK_BADGE_ICONS_JSON: &str = include_str!("../../../../assets/kick-badge-icons.json");
const EMOJI_SHORTCODES_JSON: &str = include_str!("../../../../assets/emoji-shortcodes.json");

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("failed to decode PNG asset: {0}")]
    PngDecode(String),
    #[error("failed to parse SVG: {0}")]
    SvgParse(String),
    #[error("failed to allocate pixmap {width}x{height}")]
    PixmapAlloc { width: u32, height: u32 },
    #[error("failed to construct cpui Bitmap")]
    BitmapBuild,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DonationBrandMarks {
    pub donation_alerts_svg: String,
    pub donate_pay_svg: String,
    pub donate_x_svg: String,
    pub meme_alerts_png_base64: String,
    #[serde(default)]
    pub streamlabs_svg: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotBrandMarks {
    #[serde(default)]
    pub twir_svg: String,
    #[serde(default)]
    pub streamlabs_svg: String,
    #[serde(default)]
    pub nightbot_svg: String,
    #[serde(default)]
    pub stream_elements_png_base64: String,
    #[serde(default)]
    pub fossabot_png_base64: String,
    #[serde(default)]
    pub jeetbot_png_base64: String,
    #[serde(default)]
    pub supibot_png_base64: String,
    #[serde(default)]
    pub potat_png_base64: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KickBadgeIcons {
    pub roles: HashMap<String, String>,
    pub gifts: HashMap<String, String>,
}

pub fn donation_brand_marks() -> &'static DonationBrandMarks {
    static MARKS: OnceLock<DonationBrandMarks> = OnceLock::new();
    MARKS.get_or_init(|| {
        serde_json::from_str(DONATION_BRAND_MARKS_JSON).unwrap_or(DonationBrandMarks {
            donation_alerts_svg: String::new(),
            donate_pay_svg: String::new(),
            donate_x_svg: String::new(),
            meme_alerts_png_base64: String::new(),
            streamlabs_svg: String::new(),
        })
    })
}

pub fn bot_brand_marks() -> &'static BotBrandMarks {
    static MARKS: OnceLock<BotBrandMarks> = OnceLock::new();
    MARKS.get_or_init(|| serde_json::from_str(BOT_BRAND_MARKS_JSON).unwrap_or_default())
}

fn decode_base64_png_bitmap(raw: &str) -> Option<Bitmap> {
    let payload = raw.split_once(',').map_or(raw, |(_, b)| b);
    let bytes = BASE64.decode(payload.trim()).ok()?;
    Bitmap::from_png(&bytes).ok()
}

/// Returns the cached 64×64 rasterized brand mark bitmap for a donation provider.
pub fn donation_brand_bitmap(provider: DonationProvider) -> Option<Bitmap> {
    static DA: OnceLock<Option<Bitmap>> = OnceLock::new();
    static DP: OnceLock<Option<Bitmap>> = OnceLock::new();
    static DX: OnceLock<Option<Bitmap>> = OnceLock::new();
    static MA: OnceLock<Option<Bitmap>> = OnceLock::new();
    static SL: OnceLock<Option<Bitmap>> = OnceLock::new();
    let marks = donation_brand_marks();
    match provider {
        DonationProvider::DonationAlerts => DA
            .get_or_init(|| rasterize_color_svg(&marks.donation_alerts_svg, 64, 64).ok())
            .clone(),
        DonationProvider::DonatePay => DP
            .get_or_init(|| rasterize_color_svg(&marks.donate_pay_svg, 64, 64).ok())
            .clone(),
        DonationProvider::DonateX => DX
            .get_or_init(|| rasterize_color_svg(&marks.donate_x_svg, 64, 64).ok())
            .clone(),
        DonationProvider::MemeAlerts => MA
            .get_or_init(|| decode_base64_png_bitmap(&marks.meme_alerts_png_base64))
            .clone(),
        DonationProvider::Streamlabs => SL
            .get_or_init(|| rasterize_color_svg(&marks.streamlabs_svg, 64, 64).ok())
            .clone(),
    }
}

/// Returns the cached 32×32 brand mark bitmap for a bot command source.
pub fn bot_brand_bitmap(source: BotCommandSource) -> Option<Bitmap> {
    static TWIR: OnceLock<Option<Bitmap>> = OnceLock::new();
    static JEET: OnceLock<Option<Bitmap>> = OnceLock::new();
    static FOSSA: OnceLock<Option<Bitmap>> = OnceLock::new();
    static NIGHT: OnceLock<Option<Bitmap>> = OnceLock::new();
    static SL: OnceLock<Option<Bitmap>> = OnceLock::new();
    static SE: OnceLock<Option<Bitmap>> = OnceLock::new();
    static POTAT: OnceLock<Option<Bitmap>> = OnceLock::new();
    static SUPI: OnceLock<Option<Bitmap>> = OnceLock::new();
    let marks = bot_brand_marks();
    match source {
        BotCommandSource::Twir => TWIR
            .get_or_init(|| rasterize_color_svg(&marks.twir_svg, 32, 32).ok())
            .clone(),
        BotCommandSource::Jeetbot => JEET
            .get_or_init(|| decode_base64_png_bitmap(&marks.jeetbot_png_base64))
            .clone(),
        BotCommandSource::Fossabot => FOSSA
            .get_or_init(|| decode_base64_png_bitmap(&marks.fossabot_png_base64))
            .clone(),
        BotCommandSource::Nightbot => NIGHT
            .get_or_init(|| rasterize_color_svg(&marks.nightbot_svg, 32, 32).ok())
            .clone(),
        BotCommandSource::Streamlabs => SL
            .get_or_init(|| rasterize_color_svg(&marks.streamlabs_svg, 32, 32).ok())
            .clone(),
        BotCommandSource::StreamElements => SE
            .get_or_init(|| decode_base64_png_bitmap(&marks.stream_elements_png_base64))
            .clone(),
        BotCommandSource::Potat => POTAT
            .get_or_init(|| decode_base64_png_bitmap(&marks.potat_png_base64))
            .clone(),
        BotCommandSource::Supibot => SUPI
            .get_or_init(|| decode_base64_png_bitmap(&marks.supibot_png_base64))
            .clone(),
    }
}

pub const fn bot_brand_plate_hex(source: BotCommandSource) -> Option<u32> {
    match source {
        BotCommandSource::Nightbot => Some(0x2563EB),
        BotCommandSource::Streamlabs => Some(0x09161D),
        _ => None,
    }
}

pub const fn bot_brand_icon_scale(source: BotCommandSource) -> f32 {
    match source {
        BotCommandSource::Nightbot | BotCommandSource::Streamlabs => 0.78,
        _ => 1.0,
    }
}

pub fn kick_badge_icons() -> &'static KickBadgeIcons {
    static BADGES: OnceLock<KickBadgeIcons> = OnceLock::new();
    BADGES.get_or_init(|| {
        serde_json::from_str(KICK_BADGE_ICONS_JSON).unwrap_or(KickBadgeIcons {
            roles: HashMap::new(),
            gifts: HashMap::new(),
        })
    })
}

/// Returns the embedded SVG markup for a Kick role/gift badge name or `kick-badge://<role>` URI.
pub fn kick_badge_svg(role_or_uri: &str) -> Option<&'static str> {
    let trimmed = role_or_uri.trim();
    let key = trimmed.strip_prefix("kick-badge://").unwrap_or(trimmed);
    let icons = kick_badge_icons();
    icons
        .roles
        .get(key)
        .or_else(|| icons.gifts.get(key))
        .map(String::as_str)
}

pub type EmojiShortcodeEntry = (Box<str>, Box<str>);

/// Zero-overhead view over the single sorted emoji shortcode slice (`Box<[(Box<str>, Box<str>)]>`).
#[derive(Debug, Clone, Copy)]
pub struct EmojiShortcodeTable(&'static [EmojiShortcodeEntry]);

impl EmojiShortcodeTable {
    pub fn len(self) -> usize {
        self.0.len()
    }

    pub fn is_empty(self) -> bool {
        self.0.is_empty()
    }

    pub fn get(self, shortcode: &str) -> Option<&'static str> {
        let idx = self
            .0
            .binary_search_by(|(k, _)| k.as_ref().cmp(shortcode))
            .ok()?;
        Some(self.0[idx].1.as_ref())
    }

    pub fn as_slice(self) -> &'static [EmojiShortcodeEntry] {
        self.0
    }
}

pub fn emoji_shortcodes_sorted() -> &'static [EmojiShortcodeEntry] {
    static SORTED: OnceLock<Box<[EmojiShortcodeEntry]>> = OnceLock::new();
    SORTED.get_or_init(|| {
        let map: HashMap<String, String> =
            serde_json::from_str(EMOJI_SHORTCODES_JSON).unwrap_or_default();
        let mut entries: Vec<EmojiShortcodeEntry> = map
            .into_iter()
            .map(|(k, v)| (k.into_boxed_str(), v.into_boxed_str()))
            .collect();
        entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        entries.into_boxed_slice()
    })
}

pub fn emoji_shortcodes() -> EmojiShortcodeTable {
    EmojiShortcodeTable(emoji_shortcodes_sorted())
}

pub fn lookup_emoji_shortcode(shortcode: &str) -> Option<&'static str> {
    emoji_shortcodes().get(shortcode)
}

pub fn app_window_icon() -> Result<Bitmap, AssetError> {
    Bitmap::from_png(APP_ICON_PNG).map_err(|e| AssetError::PngDecode(e.to_string()))
}

pub fn provider_logo_bitmap(provider: EmoteProvider) -> Option<Bitmap> {
    provider_logo_bitmap_for_theme(provider, false)
}

pub fn provider_logo_bitmap_for_theme(provider: EmoteProvider, is_light: bool) -> Option<Bitmap> {
    static SEVENTV_LIGHT: OnceLock<Option<Bitmap>> = OnceLock::new();
    static SEVENTV_DARK: OnceLock<Option<Bitmap>> = OnceLock::new();
    static BTTV: OnceLock<Option<Bitmap>> = OnceLock::new();
    static FFZ: OnceLock<Option<Bitmap>> = OnceLock::new();
    match provider {
        EmoteProvider::SevenTv => {
            if is_light {
                SEVENTV_LIGHT
                    .get_or_init(|| Bitmap::from_png(SEVENTV_LOGO_PNG).ok())
                    .clone()
            } else {
                SEVENTV_DARK
                    .get_or_init(|| {
                        let img = image::load_from_memory(SEVENTV_LOGO_PNG).ok()?.to_rgba8();
                        let (w, h) = img.dimensions();
                        let mut rgba = img.into_raw();
                        for px in rgba.as_chunks_mut::<4>().0 {
                            if px[3] > 0 {
                                px[0] = 255;
                                px[1] = 255;
                                px[2] = 255;
                            }
                        }
                        Bitmap::from_rgba(w, h, rgba)
                    })
                    .clone()
            }
        }
        EmoteProvider::Bttv => BTTV
            .get_or_init(|| Bitmap::from_png(BTTV_LOGO_PNG).ok())
            .clone(),
        EmoteProvider::Ffz => FFZ
            .get_or_init(|| Bitmap::from_png(FFZ_LOGO_PNG).ok())
            .clone(),
        EmoteProvider::Twitch => None,
    }
}

/// Rasterizes a multi-color SVG (such as Kick role/gift badges or donation brand marks)
/// to a straight-alpha `cpui::Bitmap`.
pub fn rasterize_color_svg(svg: &str, width_px: u32, height_px: u32) -> Result<Bitmap, AssetError> {
    let w = width_px.max(1);
    let h = height_px.max(1);
    let opts = usvg::Options::default();
    let tree = usvg::Tree::from_str(svg, &opts).map_err(|e| AssetError::SvgParse(e.to_string()))?;
    let mut pixmap = Pixmap::new(w, h).ok_or(AssetError::PixmapAlloc {
        width: w,
        height: h,
    })?;
    let tree_size = tree.size();
    let sx = w as f32 / tree_size.width().max(1.0);
    let sy = h as f32 / tree_size.height().max(1.0);
    let scale = sx.min(sy);
    let tx = (w as f32 - tree_size.width() * scale) * 0.5;
    let ty = (h as f32 - tree_size.height() * scale) * 0.5;
    let transform = Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA from tiny-skia to straight RGBA for cpui::Bitmap.
    let src = pixmap.data();
    let mut straight = vec![0u8; src.len()];
    for (dst_px, src_px) in straight
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(src.as_chunks::<4>().0)
    {
        let a = src_px[3];
        if a == 0 {
            continue;
        }
        if a == 255 {
            *dst_px = *src_px;
        } else {
            let a_u16 = u16::from(a);
            dst_px[0] = ((u16::from(src_px[0]) * 255 + a_u16 / 2) / a_u16).min(255) as u8;
            dst_px[1] = ((u16::from(src_px[1]) * 255 + a_u16 / 2) / a_u16).min(255) as u8;
            dst_px[2] = ((u16::from(src_px[2]) * 255 + a_u16 / 2) / a_u16).min(255) as u8;
            dst_px[3] = a;
        }
    }
    Bitmap::from_rgba(w, h, straight).ok_or(AssetError::BitmapBuild)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct IconCacheKey {
    icon: UiIcon,
    px: u32,
    rgba: u32,
}

/// Bounded on-demand rasterizer and cache for all monochrome `UiIcon`s.
pub struct IconCache {
    trees: HashMap<UiIcon, usvg::Tree>,
    bitmaps: HashMap<IconCacheKey, Bitmap>,
    order: VecDeque<IconCacheKey>,
    capacity: usize,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new(256)
    }
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            trees: HashMap::with_capacity(UiIcon::ALL.len()),
            bitmaps: HashMap::new(),
            order: VecDeque::new(),
            capacity: capacity.max(64),
        }
    }

    pub fn len(&self) -> usize {
        self.bitmaps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bitmaps.is_empty()
    }

    pub fn clear(&mut self) {
        self.bitmaps.clear();
        self.order.clear();
    }

    pub fn get_color(
        &mut self,
        icon: UiIcon,
        size_px: f32,
        scale_factor: f32,
        color: Color,
    ) -> Result<Bitmap, AssetError> {
        self.get(icon, size_px, scale_factor, color_to_rgba_u32(color))
    }

    pub fn get(
        &mut self,
        icon: UiIcon,
        size_px: f32,
        scale_factor: f32,
        rgba_u32: u32,
    ) -> Result<Bitmap, AssetError> {
        let px = ((size_px.max(1.0) * scale_factor.max(0.5)).round() as u32).clamp(1, 512);
        let key = IconCacheKey {
            icon,
            px,
            rgba: rgba_u32,
        };
        if let Some(existing) = self.bitmaps.get(&key) {
            return Ok(existing.clone());
        }

        let tree = match self.trees.get(&icon) {
            Some(tree) => tree,
            None => {
                let svg = icon.svg();
                let parsed = usvg::Tree::from_str(&svg, &usvg::Options::default())
                    .map_err(|e| AssetError::SvgParse(e.to_string()))?;
                self.trees.entry(icon).or_insert(parsed)
            }
        };

        let mut pixmap = Pixmap::new(px, px).ok_or(AssetError::PixmapAlloc {
            width: px,
            height: px,
        })?;
        let tree_size = tree.size();
        let sx = px as f32 / tree_size.width().max(1.0);
        let sy = px as f32 / tree_size.height().max(1.0);
        let scale = sx.min(sy);
        let tx = (px as f32 - tree_size.width() * scale) * 0.5;
        let ty = (px as f32 - tree_size.height() * scale) * 0.5;
        resvg::render(
            tree,
            Transform::from_scale(scale, scale).post_translate(tx, ty),
            &mut pixmap.as_mut(),
        );

        let r = ((rgba_u32 >> 24) & 0xFF) as u8;
        let g = ((rgba_u32 >> 16) & 0xFF) as u8;
        let b = ((rgba_u32 >> 8) & 0xFF) as u8;
        let tint_a = u16::from((rgba_u32 & 0xFF) as u8);

        let src = pixmap.data();
        let mut tinted = vec![0u8; src.len()];
        for (dst_px, src_px) in tinted
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(src.as_chunks::<4>().0)
        {
            let mask_a = u16::from(src_px[3]);
            if mask_a == 0 {
                continue;
            }
            let out_a = ((mask_a * tint_a + 127) / 255) as u8;
            if out_a == 0 {
                continue;
            }
            dst_px[0] = r;
            dst_px[1] = g;
            dst_px[2] = b;
            dst_px[3] = out_a;
        }

        let bitmap = Bitmap::from_rgba(px, px, tinted).ok_or(AssetError::BitmapBuild)?;
        if self.bitmaps.len() >= self.capacity
            && let Some(oldest) = self.order.pop_front()
        {
            self.bitmaps.remove(&oldest);
        }
        self.bitmaps.insert(key, bitmap.clone());
        self.order.push_back(key);
        Ok(bitmap)
    }
}
