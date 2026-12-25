//! System glyph outlines: CoreText supplies them for fonts whose outlines cannot be read here,
//! such as `PingFang` since macOS 15, whose glyphs are only in the undocumented `hvgl` table. The
//! character map and metrics are still read here.

use zeno::{Point, Verb};

#[cfg(target_vendor = "apple")]
pub(crate) use apple::SystemOutlines;

/// A glyph outline: points and verbs apart.
#[derive(Debug, Default, Clone)]
pub(crate) struct GlyphPath {
    pub points: Vec<Point>,
    pub verbs: Vec<Verb>,
}

impl GlyphPath {
    /// Returns the path data in the form zeno takes.
    pub(crate) fn data(&self) -> (&[Point], &[Verb]) {
        (&self.points, &self.verbs)
    }
}

impl skrifa::PathSink for GlyphPath {
    fn move_to(&mut self, x: f32, y: f32) {
        self.points.push(Point::new(x, y));
        self.verbs.push(Verb::MoveTo);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.points.push(Point::new(x, y));
        self.verbs.push(Verb::LineTo);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.points.extend([Point::new(cx, cy), Point::new(x, y)]);
        self.verbs.push(Verb::QuadTo);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.points
            .extend([Point::new(cx0, cy0), Point::new(cx1, cy1), Point::new(x, y)]);
        self.verbs.push(Verb::CurveTo);
    }

    fn close(&mut self) {
        self.verbs.push(Verb::Close);
    }
}

/// A filled glyph: 8-bit coverage, rows top to bottom. Never built off Apple platforms.
#[derive(Debug)]
#[cfg_attr(not(target_vendor = "apple"), allow(dead_code))]
pub(crate) struct Coverage {
    /// The horizontal offset of the bitmap's left edge from the pen position, in physical pixels
    /// (positive to the right).
    pub left: i32,
    /// The height of the bitmap's top edge above the baseline, in physical pixels (positive
    /// upwards).
    pub top: i32,
    /// The bitmap width in physical pixels.
    pub width: usize,
    /// The bitmap height in physical pixels.
    pub height: usize,
    /// Coverage, `width × height` bytes.
    pub data: Vec<u8>,
}

/// Uninhabited: `hvgl`-only fonts are unusable on this platform.
#[cfg(not(target_vendor = "apple"))]
pub(crate) enum SystemOutlines {}

#[cfg(not(target_vendor = "apple"))]
impl SystemOutlines {
    pub(crate) fn new(
        _path: &std::path::Path,
        _postscript: &str,
        _font: &skrifa::Font,
    ) -> Option<SystemOutlines> {
        None
    }

    pub(crate) fn ink_x(&self, _glyph: u16) -> Option<(f32, f32)> {
        match *self {}
    }

    pub(crate) fn outline(&self, _glyph: u16, _em: f32, _path: &mut GlyphPath) {
        match *self {}
    }

    pub(crate) fn fill(
        &self,
        _glyph: u16,
        _size: f32,
        _dx: f32,
        _shape: (f32, f32),
        _bold: f32,
    ) -> Option<Coverage> {
        match *self {}
    }
}

/// CoreText wrappers. Fonts are immutable and only queried; `// SAFETY:` comments give premises.
#[cfg(target_vendor = "apple")]
// `unsafe` is confined to this module's CoreText and CoreGraphics calls.
#[allow(unsafe_code)]
mod apple {
    use std::ffi::c_void;
    use std::path::Path;
    use std::ptr::NonNull;

    use objc2_core_foundation::{
        CFDictionary, CFRetained, CFString, CFType, CFURL, CGAffineTransform,
    };
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGContext, CGImageAlphaInfo, CGLineJoin, CGPath, CGPathDrawingMode,
        CGPathElement, CGPathElementType,
    };
    use objc2_core_text::{CTFont, CTFontDescriptor, kCTFontNameAttribute, kCTFontURLAttribute};
    use skrifa::Font;
    use zeno::{Point, Verb};

    use super::{Coverage, GlyphPath};

    /// Font size at which CoreText outlines are taken as 1 em; near common units per em, to keep
    /// precision.
    const SIZE: f64 = 1000.0;

    /// Characters from different ranges for checking glyph IDs.
    const PROBES: [char; 4] = ['a', '0', '中', '。'];

    /// A font whose outlines CoreText provides.
    pub(crate) struct SystemOutlines {
        /// At size [`SIZE`].
        font: CFRetained<CTFont>,
    }

    // SAFETY: CoreText fonts are immutable and documented as usable from multiple threads; this
    // type only queries the one it holds.
    unsafe impl Send for SystemOutlines {}
    // SAFETY: CoreText fonts are immutable; through `&self` threads only run read-only queries.
    unsafe impl Sync for SystemOutlines {}

    impl SystemOutlines {
        /// Provides outlines for `font`, opened here from `path`, with PostScript name
        /// `postscript`.
        ///
        /// Returns `None` on failure or if the system's glyph IDs differ from the font's. Creating
        /// from the file avoids another installed copy of the same name.
        pub(crate) fn new(path: &Path, postscript: &str, font: &Font) -> Option<SystemOutlines> {
            let descriptor = descriptor_in(path, postscript)?;
            // SAFETY: `descriptor` is valid during the call; a null matrix, which is accepted,
            // means identity.
            let system =
                unsafe { CTFont::with_font_descriptor(&descriptor, SIZE, std::ptr::null()) };

            let same = PROBES.iter().all(|&c| {
                let mut units = [0u16; 2];
                let units = c.encode_utf16(&mut units);
                let mut glyphs = [0u16; 2];
                // SAFETY: both pointers are to local arrays of length 2, at least `units.len()`,
                // valid during the call.
                let mapped = unsafe {
                    system.glyphs_for_characters(
                        NonNull::from(&mut units[0]),
                        NonNull::from(&mut glyphs[0]),
                        units.len() as isize,
                    )
                };
                let theirs = if mapped { glyphs[0] } else { 0 };
                theirs == crate::text::font::glyph(font, c)
            });
            same.then_some(SystemOutlines { font: system })
        }

        /// Appends the outline of `glyph` to `path`, scaled to 1 em = `em`, y up as in the font.
        /// Glyphs without an outline, such as a space, append nothing.
        pub(crate) fn outline(&self, glyph: u16, em: f32, path: &mut GlyphPath) {
            // SAFETY: `self.font` lives as long as `self`; a null matrix, which is accepted, means
            // no transform. A glyph without an outline yields `None`.
            let Some(outline) = (unsafe { self.font.path_for_glyph(glyph, std::ptr::null()) })
            else {
                return;
            };
            let mut sink = Sink {
                path,
                scale: em / SIZE as f32,
            };
            // SAFETY: `outline` is a valid path; `info` points to `sink` on this stack frame, and
            // `CGPathApply` calls `element` synchronously without keeping the pointer.
            unsafe { CGPath::apply(Some(&outline), (&raw mut sink).cast(), Some(element)) };
        }

        /// Returns the outline's horizontal extent in em from the pen; `None` without an outline.
        pub(crate) fn ink_x(&self, glyph: u16) -> Option<(f32, f32)> {
            let identity = CGAffineTransform {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                tx: 0.0,
                ty: 0.0,
            };
            // SAFETY: `self.font` lives as long as `self` and `identity` outlives the call.
            let outline = unsafe { self.font.path_for_glyph(glyph, &identity) }?;
            if CGPath::is_empty(Some(&outline)) {
                return None;
            }
            let bounds = CGPath::path_bounding_box(Some(&outline));
            let left = bounds.origin.x / SIZE;
            let right = (bounds.origin.x + bounds.size.width) / SIZE;
            Some((left as f32, right as f32))
        }

        /// Fills `glyph` into a coverage bitmap; `None` without an outline.
        ///
        /// `size` is in physical pixels, `dx` the subpixel shift, `slant` the tangent of the shear
        /// angle, `squeeze` the factor on the width and `bold` the stroke width in pixels.
        pub(crate) fn fill(
            &self,
            glyph: u16,
            size: f32,
            dx: f32,
            (slant, squeeze): (f32, f32),
            bold: f32,
        ) -> Option<Coverage> {
            let scale = f64::from(size) / SIZE;
            // CoreGraphics y points up, so positive slant leans right.
            let transform = CGAffineTransform {
                a: scale * f64::from(squeeze),
                b: 0.0,
                c: scale * f64::from(slant),
                d: scale,
                tx: f64::from(dx),
                ty: 0.0,
            };
            // SAFETY: `self.font` lives as long as `self` and `transform` outlives the call.
            let outline = unsafe { self.font.path_for_glyph(glyph, &transform) }?;
            if CGPath::is_empty(Some(&outline)) {
                return None;
            }
            let bounds = CGPath::path_bounding_box(Some(&outline));
            // A stroke extends half its width on each side.
            let grow = f64::from(bold) / 2.0;
            let (left, bottom) = (
                (bounds.origin.x - grow).floor(),
                (bounds.origin.y - grow).floor(),
            );
            let right = (bounds.origin.x + bounds.size.width + grow).ceil();
            let top = (bounds.origin.y + bounds.size.height + grow).ceil();
            let (width, height) = ((right - left) as usize, (top - bottom) as usize);
            if width == 0 || height == 0 {
                return None;
            }

            let mut data = vec![0u8; width * height];
            // SAFETY: `data` holds `width × height` bytes, `width` per row, matching the sizes;
            // alpha-only bitmaps take no color space. `data` outlives `context` and does not move.
            let context = unsafe {
                CGBitmapContextCreate(
                    data.as_mut_ptr().cast(),
                    width,
                    height,
                    8,
                    width,
                    None,
                    CGImageAlphaInfo::Only.0,
                )
            }?;
            // The origin is bottom left but memory starts at the top row, as in `Coverage`.
            CGContext::translate_ctm(Some(&context), -left, -bottom);
            CGContext::add_path(Some(&context), Some(&outline));
            if bold > 0.0 {
                CGContext::set_line_width(Some(&context), f64::from(bold));
                CGContext::set_line_join(Some(&context), CGLineJoin::Round);
                CGContext::draw_path(Some(&context), CGPathDrawingMode::FillStroke);
            } else {
                CGContext::fill_path(Some(&context));
            }
            CGContext::flush(Some(&context));
            drop(context);

            Some(Coverage {
                left: left as i32,
                top: top as i32,
                width,
                height,
                data,
            })
        }
    }

    /// Returns a descriptor for `postscript` in the file `path`, giving both URL and name.
    ///
    /// A missing name yields another font, which the caller's glyph ID check rejects.
    fn descriptor_in(path: &Path, postscript: &str) -> Option<CFRetained<CTFontDescriptor>> {
        let url = CFURL::from_file_path(path)?;
        let name = CFString::from_str(postscript);
        // SAFETY: both keys are CoreText constant strings valid for the process lifetime.
        let keys = unsafe { [kCTFontURLAttribute, kCTFontNameAttribute] };
        let values: [&CFType; 2] = [url.as_ref(), name.as_ref()];
        let attributes = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
        // SAFETY: the keys are descriptor attribute names, the values have the required types
        // (file URL, string) and live during the call.
        Some(unsafe { CTFontDescriptor::with_attributes(attributes.as_opaque()) })
    }

    /// Receives path elements as zeno points and verbs.
    struct Sink<'a> {
        path: &'a mut GlyphPath,
        /// From CoreText units to output units.
        scale: f32,
    }

    /// Appends one path element to the [`Sink`] at `info`; the `CGPathApply` callback.
    ///
    /// # Safety
    ///
    /// `info` points to a live `Sink` borrowed nowhere else; `element` and its points are valid
    /// during the call, as many as its type needs.
    unsafe extern "C-unwind" fn element(info: *mut c_void, element: NonNull<CGPathElement>) {
        // SAFETY: `info` is the pointer passed to `CGPathApply`, to a `Sink` alive until it
        // returns; `CGPathApply` guarantees `element` is valid during the callback.
        let (sink, element) = unsafe { (&mut *info.cast::<Sink>(), element.as_ref()) };
        let scale = sink.scale;
        let point = |i: usize| {
            // SAFETY: `i` is below the point count of the element's type: one for moves and
            // lines, two for quadratic and three for cubic curves.
            let p = unsafe { *element.points.as_ptr().add(i) };
            Point::new(p.x as f32 * scale, p.y as f32 * scale)
        };
        let (verb, count) = match element.r#type {
            CGPathElementType::MoveToPoint => (Verb::MoveTo, 1),
            CGPathElementType::AddLineToPoint => (Verb::LineTo, 1),
            CGPathElementType::AddQuadCurveToPoint => (Verb::QuadTo, 2),
            CGPathElementType::AddCurveToPoint => (Verb::CurveTo, 3),
            CGPathElementType::CloseSubpath => (Verb::Close, 0),
            _ => return,
        };
        sink.path.verbs.push(verb);
        sink.path.points.extend((0..count).map(point));
    }

    // Only used by macOS tests.
    #[cfg(all(test, target_os = "macos"))]
    mod tests;
}
