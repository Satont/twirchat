use cpui::Color;

pub const BLACK: &str = "#000000";
pub const WHITE: &str = "#ffffff";

/// Normalizes `#RGB` or `#RRGGBB` (with or without `#`) into lowercase `#rrggbb`.
pub fn normalize_palette_color(input: &str) -> Option<String> {
    let trimmed = input.trim().to_ascii_lowercase();
    let hex = trimmed.strip_prefix('#').unwrap_or(&trimmed);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let mut out = String::with_capacity(7);
            out.push('#');
            for ch in hex.chars() {
                out.push(ch);
                out.push(ch);
            }
            Some(out)
        }
        6 => Some(format!("#{hex}")),
        _ => None,
    }
}

/// Normalizes `#RGB`, `#RRGGBB`, or `#RRGGBBAA` into lowercase `#rrggbb` or `#rrggbbaa`.
pub fn normalize_palette_background(input: &str) -> Option<String> {
    let trimmed = input.trim().to_ascii_lowercase();
    let hex = trimmed.strip_prefix('#').unwrap_or(&trimmed);
    if hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(format!("#{hex}"));
    }
    normalize_palette_color(input)
}

pub fn hex_channels(hex: &str) -> Option<[u8; 3]> {
    let norm = normalize_palette_color(hex)?;
    let r = u8::from_str_radix(&norm[1..3], 16).ok()?;
    let g = u8::from_str_radix(&norm[3..5], 16).ok()?;
    let b = u8::from_str_radix(&norm[5..7], 16).ok()?;
    Some([r, g, b])
}

pub fn hex_channels_rgba(hex: &str) -> Option<[u8; 4]> {
    let norm = normalize_palette_background(hex)?;
    let r = u8::from_str_radix(&norm[1..3], 16).ok()?;
    let g = u8::from_str_radix(&norm[3..5], 16).ok()?;
    let b = u8::from_str_radix(&norm[5..7], 16).ok()?;
    let a = if norm.len() == 9 {
        u8::from_str_radix(&norm[7..9], 16).ok()?
    } else {
        255
    };
    Some([r, g, b, a])
}

pub fn to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

pub fn mix_channels(from: [u8; 3], to: [u8; 3], ratio: f64) -> [u8; 3] {
    let mix = |a: u8, b: u8| -> u8 {
        let v = f64::from(a) + (f64::from(b) - f64::from(a)) * ratio;
        v.round().clamp(0.0, 255.0) as u8
    };
    [
        mix(from[0], to[0]),
        mix(from[1], to[1]),
        mix(from[2], to[2]),
    ]
}

pub fn hex_mix(from: &str, to: &str, ratio: f64) -> String {
    match (hex_channels(from), hex_channels(to)) {
        (Some(a), Some(b)) => to_hex(mix_channels(a, b, ratio)),
        _ => from.to_string(),
    }
}

pub fn with_alpha(hex: &str, alpha: f32) -> Color {
    match hex_channels(hex) {
        Some([r, g, b]) => color_rgba_u8(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8),
        None => parse_color(hex)
            .map(|c| c.alpha(alpha.clamp(0.0, 1.0)))
            .unwrap_or_else(|| Color::hex(0x000000).alpha(alpha.clamp(0.0, 1.0))),
    }
}

pub fn color_rgb_u8(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: 1.0,
    }
}

pub fn color_rgba_u8(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: f32::from(a) / 255.0,
    }
}

pub fn color_to_rgba_u32(c: Color) -> u32 {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    let a = (c.a.clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 24) | (g << 16) | (b << 8) | a
}

pub fn color_to_hex(c: Color) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    to_hex([r, g, b])
}

/// Parses CSS hex (`#rgb`, `#rrggbb`, `#rrggbbaa`), `rgb(...)`, `rgba(...)`, or `transparent`.
pub fn parse_color(input: &str) -> Option<Color> {
    let trimmed = input.trim();
    if trimmed.eq_ignore_ascii_case("transparent") {
        return Some(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        });
    }
    if let Some([r, g, b, a]) = hex_channels_rgba(trimmed) {
        return Some(color_rgba_u8(r, g, b, a));
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() == 4 {
            let r = parts[0].parse::<f32>().ok()?.clamp(0.0, 255.0);
            let g = parts[1].parse::<f32>().ok()?.clamp(0.0, 255.0);
            let b = parts[2].parse::<f32>().ok()?.clamp(0.0, 255.0);
            let a = parts[3].parse::<f32>().ok()?.clamp(0.0, 1.0);
            return Some(Color {
                r: r / 255.0,
                g: g / 255.0,
                b: b / 255.0,
                a,
            });
        }
    }
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() == 3 {
            let r = parts[0].parse::<f32>().ok()?.clamp(0.0, 255.0);
            let g = parts[1].parse::<f32>().ok()?.clamp(0.0, 255.0);
            let b = parts[2].parse::<f32>().ok()?.clamp(0.0, 255.0);
            return Some(Color {
                r: r / 255.0,
                g: g / 255.0,
                b: b / 255.0,
                a: 1.0,
            });
        }
    }
    None
}

fn linear_channel(value: u8) -> f64 {
    let c = f64::from(value) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    0.2126 * linear_channel(rgb[0])
        + 0.7152 * linear_channel(rgb[1])
        + 0.0722 * linear_channel(rgb[2])
}

pub fn contrast_ratio(lum_a: f64, lum_b: f64) -> f64 {
    (lum_a.max(lum_b) + 0.05) / (lum_a.min(lum_b) + 0.05)
}

pub fn contrast_foreground(background_luminance: f64) -> &'static str {
    if contrast_ratio(0.0, background_luminance) >= contrast_ratio(1.0, background_luminance) {
        BLACK
    } else {
        WHITE
    }
}

pub fn mix_until_readable(foreground: [u8; 3], background_luminance: f64, target: &str) -> String {
    let target_channels = hex_channels(target).unwrap_or([255, 255, 255]);
    let direction: f64 = if target == WHITE { 1.0 } else { -1.0 };
    for step in 1..10 {
        let mixed = mix_channels(foreground, target_channels, f64::from(step) / 10.0);
        let mixed_lum = relative_luminance(mixed);
        if direction * (mixed_lum - background_luminance) > 0.0
            && contrast_ratio(mixed_lum, background_luminance) >= 4.5
        {
            return to_hex(mixed);
        }
    }
    target.to_string()
}

/// Ensures `foreground` achieves WCAG AA 4.5:1 contrast against `background`,
/// mixing in 10% sRGB steps toward `#ffffff` or `#000000` just like GPUIX `readableOn()`.
pub fn readable_on(foreground: &str, background: &str) -> String {
    let (Some(fg), Some(bg)) = (hex_channels(foreground), hex_channels(background)) else {
        return foreground.to_string();
    };
    let bg_lum = relative_luminance(bg);
    if contrast_ratio(relative_luminance(fg), bg_lum) >= 4.5 {
        return to_hex(fg);
    }
    mix_until_readable(fg, bg_lum, contrast_foreground(bg_lum))
}

pub fn readable_color_on(foreground: &str, background: Color) -> Color {
    let bg_hex = color_to_hex(background);
    let lifted = readable_on(foreground, &bg_hex);
    parse_color(&lifted).unwrap_or(Color::hex(0xECEBF1))
}
