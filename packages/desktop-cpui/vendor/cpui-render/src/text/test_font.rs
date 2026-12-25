//! Minimal TrueType fonts for tests, with chosen names, weight and style.

/// Returns a minimal TrueType font without characters, whose typographic names equal the legacy
/// ones.
pub(crate) fn font(family: &str, subfamily: &str, weight: u16, italic: bool) -> Vec<u8> {
    font_covering(family, subfamily, weight, italic, &[])
}

/// Like [`font`], mapping each of `chars` to a blank glyph.
pub(crate) fn font_covering(
    family: &str,
    subfamily: &str,
    weight: u16,
    italic: bool,
    chars: &[char],
) -> Vec<u8> {
    let names = Names {
        family,
        subfamily,
        typographic_family: Some(family),
        typographic_subfamily: Some(subfamily),
    };
    let glyphs: Vec<_> = chars.iter().map(|&c| (c, 500, None)).collect();
    build(&names, weight, italic, &glyphs, &[])
}

/// Returns a regular test font with the given `(char, advance, [x0, y0, x1, y1])` rectangles in
/// 1000-unit em space (ascent 800, descent -200).
pub(crate) fn font_with_glyphs(family: &str, glyphs: &[(char, u16, [i16; 4])]) -> Vec<u8> {
    let names = Names {
        family,
        subfamily: "Regular",
        typographic_family: Some(family),
        typographic_subfamily: Some("Regular"),
    };
    let entries: Vec<_> = glyphs.iter().map(|&(c, adv, r)| (c, adv, Some(r))).collect();
    build(&names, 400, false, &entries, &[])
}

/// Returns a regular test font with the given glyphs and a `GSUB` single substitution for
/// `feature` replacing `from` with `to`.
pub(crate) fn font_with_substitution(
    family: &str,
    glyphs: &[(char, u16, [i16; 4])],
    feature: &[u8; 4],
    from: char,
    to: char,
) -> Vec<u8> {
    let names = Names {
        family,
        subfamily: "Regular",
        typographic_family: Some(family),
        typographic_subfamily: Some("Regular"),
    };
    let entries: Vec<_> = glyphs.iter().map(|&(c, adv, r)| (c, adv, Some(r))).collect();
    let mut chars: Vec<char> = entries.iter().map(|&(c, ..)| c).collect();
    chars.sort_unstable();
    let id = |c: char| chars.binary_search(&c).unwrap() as u16 + 1;
    let mut tables = font_tables(&names, 400, false, &entries, &[]);
    tables.push((b"GSUB", gsub(feature, id(from), id(to))));
    pack(tables)
}

/// Returns a 500-unit font with signed kerning adjustments for the given pairs.
pub(crate) fn font_with_kerning(family: &str, chars: &str, pairs: &[(char, char, i16)]) -> Vec<u8> {
    let names = Names {
        family,
        subfamily: "Regular",
        typographic_family: Some(family),
        typographic_subfamily: Some("Regular"),
    };
    let glyphs: Vec<_> = chars
        .chars()
        .map(|c| (c, 500, (c != ' ').then_some([0, 0, 450, 700])))
        .collect();
    build(&names, 400, false, &glyphs, pairs)
}

/// Returns a font whose `A` is drawn in color from two layers, as `COLR` version 0 lists them: the
/// rectangle of `B` in opaque red, then that of `C` over it in half transparent blue.
pub(crate) fn color_font() -> Vec<u8> {
    let mut colr = Vec::new();
    for value in [0, 1] {
        be16(&mut colr, value);
    }
    be32(&mut colr, 14);
    be32(&mut colr, 20);
    be16(&mut colr, 2);
    for value in [1, 0, 2, 2, 0, 3, 1] {
        be16(&mut colr, value);
    }
    color_tables(colr)
}

/// Returns a font whose `A` is `COLR` version 1: the rectangle of `B`, 600 units wide, painted with
/// a linear gradient from opaque red at its left edge to half transparent blue at its right.
pub(crate) fn gradient_font() -> Vec<u8> {
    let mut graph = Vec::new();
    // PaintGlyph of B, whose paint follows it.
    graph.push(10);
    be24(&mut graph, 6);
    be16(&mut graph, 2);
    // PaintLinearGradient from (0, 0) to (600, 0), its color line 16 bytes in.
    graph.push(4);
    be24(&mut graph, 16);
    for value in [0, 0, 600, 0, 0, 600] {
        be16(&mut graph, value);
    }
    // Pad, two stops: red at 0, blue at 1 (F2Dot14, 16384 is 1).
    graph.push(0);
    be16(&mut graph, 2);
    for value in [0, 0, 16384, 16384, 1, 16384] {
        be16(&mut graph, value);
    }
    color_tables(colr_v1(&graph))
}

/// Returns a font whose `A` is `COLR` version 1: the rectangle of `B` in opaque red, composited
/// with `SrcIn` by that of `C` in half transparent blue, which leaves the blue where both are.
pub(crate) fn composite_font() -> Vec<u8> {
    let mut graph = Vec::new();
    // PaintComposite: source 8 bytes in, mode SrcIn (5), backdrop 19 bytes in.
    graph.push(32);
    be24(&mut graph, 8);
    graph.push(5);
    be24(&mut graph, 19);
    for (glyph, palette) in [(3, 1), (2, 0)] {
        // PaintGlyph, then the PaintSolid it fills with.
        graph.push(10);
        be24(&mut graph, 6);
        be16(&mut graph, glyph);
        graph.push(2);
        be16(&mut graph, palette);
        be16(&mut graph, 16384);
    }
    color_tables(colr_v1(&graph))
}

/// Returns a font whose `A` is `COLR` version 1: the rectangle of `B` painted with a sweep
/// gradient around its center, one full turn counterclockwise from the right, from opaque red to
/// half transparent blue.
pub(crate) fn sweep_font() -> Vec<u8> {
    let mut graph = Vec::new();
    // PaintGlyph of B, then PaintSweepGradient around (300, 300), its color line 12 bytes in. The
    // angles are in half turns from the left (F2Dot14): -1 is the right-hand direction, 1 a full
    // turn on.
    graph.push(10);
    be24(&mut graph, 6);
    be16(&mut graph, 2);
    graph.push(8);
    be24(&mut graph, 12);
    for value in [300, 300, (-16384i16) as u16, 16384] {
        be16(&mut graph, value);
    }
    graph.push(0);
    be16(&mut graph, 2);
    for value in [0, 0, 16384, 16384, 1, 16384] {
        be16(&mut graph, value);
    }
    color_tables(colr_v1(&graph))
}

/// A `COLR` version 1 table whose only base glyph, `A` (glyph 1), is painted by `graph`.
fn colr_v1(graph: &[u8]) -> Vec<u8> {
    let mut colr = Vec::new();
    be16(&mut colr, 1);
    // No version 0 records; the list of base glyphs follows the 34 bytes of header.
    for value in [0, 0, 0, 0, 0, 0] {
        be16(&mut colr, value);
    }
    be32(&mut colr, 34);
    for _ in 0..4 {
        be32(&mut colr, 0);
    }
    // One base glyph, A, painted by what follows the list.
    be32(&mut colr, 1);
    be16(&mut colr, 1);
    be32(&mut colr, 10);
    colr.extend_from_slice(graph);
    colr
}

/// The tables of the fonts above around their `COLR`: `A`, drawn in color, and `B` and `C`, two
/// rectangles; a palette of opaque red and half transparent blue.
fn color_tables(colr: Vec<u8>) -> Vec<u8> {
    let names = Names {
        family: "CpuiColor",
        subfamily: "Regular",
        typographic_family: None,
        typographic_subfamily: None,
    };
    let glyphs = [
        ('A', 1000, None),
        ('B', 1000, Some([0, 0, 600, 600])),
        ('C', 1000, Some([300, 300, 900, 900])),
    ];
    let mut tables = font_tables(&names, 400, false, &glyphs, &[]);
    // Glyphs follow `.notdef` in character order: A is 1, B 2 and C 3.
    let mut cpal = Vec::new();
    for value in [0, 2, 1, 2] {
        be16(&mut cpal, value);
    }
    be32(&mut cpal, 14);
    be16(&mut cpal, 0);
    // Blue, green, red and alpha.
    cpal.extend([0, 0, 255, 255, 255, 0, 0, 128]);
    tables.extend([(b"COLR", colr), (b"CPAL", cpal)]);
    pack(tables)
}

/// Returns a font mapping each of `chars` to a blank glyph, with an empty `COLR` table when
/// `colored`: what tells a color emoji font from a text font.
pub(crate) fn emoji_font(family: &str, chars: &[char], colored: bool) -> Vec<u8> {
    let glyphs: Vec<_> = chars.iter().map(|&c| (c, 500, None)).collect();
    pack(emoji_tables(family, &glyphs, colored))
}

/// Returns a color emoji font like [`emoji_font`] that draws the two regional indicators of `flag`,
/// which must be among `chars`, as one glyph 900 units wide, the way emoji fonts compose a flag: a
/// `ccmp` rule replaces the pair with the glyph of [`FLAG`].
pub(crate) fn flag_font(family: &str, chars: &[char], flag: [char; 2]) -> Vec<u8> {
    let mut glyphs: Vec<_> = chars.iter().map(|&c| (c, 500, None)).collect();
    glyphs.push((FLAG, 900, None));
    let mut tables = emoji_tables(family, &glyphs, true);
    // Glyphs follow `.notdef` in character order.
    let mut sorted: Vec<char> = glyphs.iter().map(|&(c, ..)| c).collect();
    sorted.sort_unstable();
    let [first, second, joined] =
        [flag[0], flag[1], FLAG].map(|c| sorted.binary_search(&c).unwrap() as u16 + 1);
    tables.push((b"GSUB", ligature(first, second, joined)));
    pack(tables)
}

/// The private use character whose glyph is the flag of [`flag_font`].
const FLAG: char = '\u{f0000}';

/// The tables of [`emoji_font`]: a glyph for each character, and the `COLR` table when `colored`.
fn emoji_tables(
    family: &str,
    glyphs: &[(char, u16, Option<[i16; 4]>)],
    colored: bool,
) -> Vec<(&'static [u8; 4], Vec<u8>)> {
    let names = Names {
        family,
        subfamily: "Regular",
        typographic_family: Some(family),
        typographic_subfamily: Some("Regular"),
    };
    let mut tables = font_tables(&names, 400, false, glyphs, &[]);
    if colored {
        // Version 0 without base glyphs or layers.
        let mut colr = Vec::new();
        for value in [0, 0] {
            be16(&mut colr, value);
        }
        be32(&mut colr, 14);
        be32(&mut colr, 14);
        be16(&mut colr, 0);
        tables.push((b"COLR", colr));
    }
    tables
}

/// A `GSUB` table whose one rule, the `ccmp` feature of every script, replaces glyph `first`
/// followed by glyph `second` with `joined`.
fn ligature(first: u16, second: u16, joined: u16) -> Vec<u8> {
    let mut out = Vec::new();
    // Version 1.0, then the lists of scripts, features and lookups.
    be32(&mut out, 0x0001_0000);
    for offset in [10, 30, 44] {
        be16(&mut out, offset);
    }
    // One script, `DFLT`: no languages but the default, whose only feature is the first.
    be16(&mut out, 1);
    out.extend_from_slice(b"DFLT");
    for value in [8, 4, 0, 0, 0xffff, 1, 0] {
        be16(&mut out, value);
    }
    // One feature, `ccmp`, of the first lookup.
    be16(&mut out, 1);
    out.extend_from_slice(b"ccmp");
    for value in [8, 0, 1, 0] {
        be16(&mut out, value);
    }
    // One lookup of ligatures (type 4) with one subtable.
    for value in [1, 4, 4, 0, 1, 8] {
        be16(&mut out, value);
    }
    // The subtable: its coverage 18 bytes in, and one set of one ligature of two glyphs.
    for value in [1, 18, 1, 8, 1, 4, joined, 2, second] {
        be16(&mut out, value);
    }
    // The coverage: the glyph a ligature starts with.
    for value in [1, 1, first] {
        be16(&mut out, value);
    }
    out
}

/// Returns a 500-unit font with a `trak` table adding 40 units to every character at any size,
/// and the `STAT` table that has shaping apply it.
pub(crate) fn tracked_font(family: &str, chars: &str) -> Vec<u8> {
    let names = Names {
        family,
        subfamily: "Regular",
        typographic_family: None,
        typographic_subfamily: None,
    };
    let glyphs: Vec<_> = chars
        .chars()
        .map(|c| (c, 500, (c != ' ').then_some([0, 0, 450, 700])))
        .collect();
    let mut tables = font_tables(&names, 400, false, &glyphs, &[]);
    let mut trak = Vec::new();
    // Version 1.0, format 0, the horizontal data at 12 and none vertical.
    for value in [1, 0, 0, 12, 0, 0] {
        be16(&mut trak, value);
    }
    // One track of one size: the sizes follow its entry, and its value follows them.
    be16(&mut trak, 1);
    be16(&mut trak, 1);
    be32(&mut trak, 28);
    be32(&mut trak, 0);
    be16(&mut trak, 256);
    be16(&mut trak, 32);
    be32(&mut trak, 12 << 16);
    be16(&mut trak, 40);
    let mut stat = Vec::new();
    for value in [1, 2, 8, 0] {
        be16(&mut stat, value);
    }
    be32(&mut stat, 0);
    be16(&mut stat, 0);
    be32(&mut stat, 0);
    be16(&mut stat, 2);
    tables.extend([(b"STAT", stat), (b"trak", trak)]);
    pack(tables)
}

/// Returns a font whose advances and the outline of A change with optical size.
pub(crate) fn optical_font() -> Vec<u8> {
    let names = Names {
        family: "CpuiOptical",
        subfamily: "Regular",
        typographic_family: None,
        typographic_subfamily: None,
    };
    let rect = Some([0, 0, 450, 700]);
    let mut tables = font_tables(
        &names,
        400,
        false,
        &[('0', 500, rect), ('A', 500, rect)],
        &[],
    );

    let mut fvar = Vec::new();
    for value in [1, 0, 16, 2, 1, 20, 0, 8] {
        be16(&mut fvar, value);
    }
    fvar.extend(b"opsz");
    for value in [10, 20, 40] {
        be32(&mut fvar, value << 16);
    }
    be16(&mut fvar, 0);
    be16(&mut fvar, 256);

    let mut hvar = Vec::new();
    be16(&mut hvar, 1);
    be16(&mut hvar, 0);
    for value in [20, 0, 0, 0] {
        be32(&mut hvar, value);
    }
    // One variation region, from the default to the maximum on the `opsz` axis.
    be16(&mut hvar, 1);
    be32(&mut hvar, 12);
    be16(&mut hvar, 1);
    be32(&mut hvar, 22);
    for value in [1, 1, 0, 0x4000, 0x4000] {
        be16(&mut hvar, value);
    }
    // Item deltas for .notdef, 0 and A, in glyph ID order.
    for value in [3, 1, 1, 0, 0, 200, 200] {
        be16(&mut hvar, value);
    }
    // Map the midpoint between the default and maximum to one quarter of their distance.
    let mut avar = Vec::new();
    for value in [
        1, 0, 0, 1, 4, 0xc000, 0xc000, 0, 0, 0x2000, 0x1000, 0x4000, 0x4000,
    ] {
        be16(&mut avar, value);
    }

    let mut gvar = Vec::new();
    for value in [1, 0, 1, 0] {
        be16(&mut gvar, value);
    }
    be32(&mut gvar, 28);
    be16(&mut gvar, 3);
    be16(&mut gvar, 0);
    be32(&mut gvar, 28);
    // Short offsets, in two-byte units. Only glyph 2 (A) has variation data.
    for value in [0, 0, 0, 15] {
        be16(&mut gvar, value);
    }
    // One tuple with an embedded peak at maximum optical size.
    for value in [1, 10, 19, 0xa000, 0x4000] {
        be16(&mut gvar, value);
    }
    gvar.push(0); // Applies to all points.
    // Move the two right corners of A rightward by 200 units, keeping all y positions.
    gvar.push(0x47);
    for value in [0, 0, 200, 200, 0, 0, 0, 0] {
        be16(&mut gvar, value);
    }
    gvar.extend([0x87, 0]);

    tables.extend([
        (b"fvar", fvar),
        (b"avar", avar),
        (b"HVAR", hvar),
        (b"gvar", gvar),
    ]);
    pack(tables)
}

/// A face's names: the legacy family of up to four styles, and the typographic names of the whole
/// family, which some fonts omit.
pub(crate) struct Names<'a> {
    pub(crate) family: &'a str,
    pub(crate) subfamily: &'a str,
    pub(crate) typographic_family: Option<&'a str>,
    pub(crate) typographic_subfamily: Option<&'a str>,
}

/// Returns a minimal TrueType font named by `names`, without characters.
pub(crate) fn named(names: &Names<'_>, weight: u16, italic: bool) -> Vec<u8> {
    build(names, weight, italic, &[], &[])
}

fn build(
    names: &Names<'_>,
    weight: u16,
    italic: bool,
    glyphs: &[(char, u16, Option<[i16; 4]>)],
    pairs: &[(char, char, i16)],
) -> Vec<u8> {
    pack(font_tables(names, weight, italic, glyphs, pairs))
}

fn font_tables(
    names: &Names<'_>,
    weight: u16,
    italic: bool,
    glyphs: &[(char, u16, Option<[i16; 4]>)],
    pairs: &[(char, char, i16)],
) -> Vec<(&'static [u8; 4], Vec<u8>)> {
    let bold = weight >= 600;
    let mut sorted = glyphs.to_vec();
    sorted.sort_unstable_by_key(|&(c, ..)| c);
    let chars: Vec<char> = sorted.iter().map(|&(c, ..)| c).collect();
    // `.notdef`, then one glyph per character in codepoint order.
    let count = sorted.len() as u16 + 1;
    let (glyf_table, loca_table) = glyf_and_loca(&sorted);
    let max_advance = sorted.iter().map(|&(_, a, _)| a).max().unwrap_or(500).max(500);
    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"OS/2", os2(weight, bold, italic)),
        (b"cmap", cmap(&chars)),
        (b"glyf", glyf_table),
        (b"head", head(bold, italic)),
        (b"hhea", hhea(count, max_advance)),
        (b"hmtx", hmtx(&sorted)),
        (b"loca", loca_table),
        (b"maxp", maxp(count, sorted.iter().any(|g| g.2.is_some()))),
        (b"name", name(names)),
        (b"post", post()),
    ];
    if !pairs.is_empty() {
        tables.push((b"kern", kern(&chars, pairs)));
    }
    tables
}

fn pack(mut tables: Vec<(&[u8; 4], Vec<u8>)>) -> Vec<u8> {
    tables.sort_by_key(|(tag, _)| *tag);

    let count = tables.len() as u16;
    let mut power = 1u16;
    while power * 2 <= count {
        power *= 2;
    }
    let mut out = Vec::new();
    be32(&mut out, 0x0001_0000);
    be16(&mut out, count);
    be16(&mut out, power * 16);
    be16(&mut out, power.trailing_zeros() as u16);
    be16(&mut out, count * 16 - power * 16);

    let mut offset = 12 + 16 * u32::from(count);
    let mut body = Vec::new();
    for (tag, data) in &tables {
        out.extend_from_slice(*tag);
        be32(&mut out, checksum(data));
        be32(&mut out, offset);
        be32(&mut out, data.len() as u32);
        body.extend_from_slice(data);
        let padded = (data.len() + 3) & !3;
        body.resize(body.len() + padded - data.len(), 0);
        offset += padded as u32;
    }
    out.extend_from_slice(&body);
    out
}

/// Builds a `GSUB` table with one single-substitution lookup for `feature`.
fn gsub(feature: &[u8; 4], from: u16, to: u16) -> Vec<u8> {
    let mut out = Vec::new();
    be32(&mut out, 0x0001_0000);
    be16(&mut out, 10); // ScriptList
    be16(&mut out, 30); // FeatureList
    be16(&mut out, 44); // LookupList
    // ScriptList: DFLT script whose default language uses feature 0.
    be16(&mut out, 1);
    out.extend_from_slice(b"DFLT");
    be16(&mut out, 8);
    be16(&mut out, 4);
    be16(&mut out, 0);
    be16(&mut out, 0);
    be16(&mut out, 0xffff);
    be16(&mut out, 1);
    be16(&mut out, 0);
    // FeatureList
    be16(&mut out, 1);
    out.extend_from_slice(feature);
    be16(&mut out, 8);
    be16(&mut out, 0);
    be16(&mut out, 1);
    be16(&mut out, 0);
    // LookupList: one single-substitution lookup, format 1.
    be16(&mut out, 1);
    be16(&mut out, 4);
    be16(&mut out, 1);
    be16(&mut out, 0);
    be16(&mut out, 1);
    be16(&mut out, 8);
    be16(&mut out, 1);
    be16(&mut out, 6);
    be16(&mut out, (i32::from(to) - i32::from(from)) as i16 as u16);
    be16(&mut out, 1);
    be16(&mut out, 1);
    be16(&mut out, from);
    out
}

/// Builds a horizontal format 0 `kern` subtable.
fn kern(chars: &[char], pairs: &[(char, char, i16)]) -> Vec<u8> {
    let id = |c| chars.binary_search(&c).unwrap() as u16 + 1;
    let mut pairs: Vec<_> = pairs.iter().map(|&(a, b, value)| (id(a), id(b), value)).collect();
    pairs.sort_unstable();
    let count = pairs.len() as u16;
    let selector = count.ilog2() as u16;
    let search = 6 << selector;
    let mut table = Vec::new();
    for value in [
        0,
        1,
        0,
        14 + 6 * count,
        1,
        count,
        search,
        selector,
        6 * count - search,
    ] {
        be16(&mut table, value);
    }
    for (a, b, value) in pairs {
        be16(&mut table, a);
        be16(&mut table, b);
        be16(&mut table, value as u16);
    }
    table
}

/// Returns a minimal TrueType collection.
pub(crate) fn collection(faces: &[(&str, &str, u16, bool)]) -> Vec<u8> {
    let mut fonts: Vec<Vec<u8>> = faces
        .iter()
        .map(|(family, subfamily, weight, italic)| font(family, subfamily, *weight, *italic))
        .collect();
    let header = 12 + 4 * fonts.len() as u32;
    let mut offsets = Vec::new();
    let mut start = header;
    for font in &fonts {
        offsets.push(start);
        start += font.len() as u32;
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"ttcf");
    be32(&mut out, 0x0001_0000);
    be32(&mut out, fonts.len() as u32);
    for offset in &offsets {
        be32(&mut out, *offset);
    }
    for (font, start) in fonts.iter_mut().zip(offsets) {
        // Table offsets in a collection are from the start of the file.
        let count = u16::from_be_bytes([font[4], font[5]]) as usize;
        for index in 0..count {
            let at = 12 + 16 * index + 8;
            let offset = u32::from_be_bytes(font[at..at + 4].try_into().unwrap());
            font[at..at + 4].copy_from_slice(&(start + offset).to_be_bytes());
        }
        out.extend_from_slice(font);
    }
    out
}

/// Sums big-endian 4-byte words, zero-padding the tail.
fn checksum(data: &[u8]) -> u32 {
    let mut sum = 0u32;
    for chunk in data.chunks(4) {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(word));
    }
    sum
}

fn be16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn be24(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_be_bytes()[1..]);
}

fn be32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_be_bytes());
}

/// `head` table. Style only sets `macStyle`; fontconfig mainly reads `OS/2`.
fn head(bold: bool, italic: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(54);
    be32(&mut out, 0x0001_0000);
    be32(&mut out, 0x0001_0000);
    be32(&mut out, 0);
    be32(&mut out, 0x5F0F_3CF5);
    be16(&mut out, 0x0003);
    be16(&mut out, 1000);
    out.extend_from_slice(&[0; 16]);
    for value in [0i16, 0, 1000, 1000] {
        be16(&mut out, value as u16);
    }
    be16(&mut out, u16::from(bold) | u16::from(italic) << 1);
    be16(&mut out, 8);
    be16(&mut out, 2);
    be16(&mut out, 0);
    be16(&mut out, 0);
    assert_eq!(out.len(), 54);
    out
}

fn hhea(glyphs: u16, max_advance: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(36);
    be32(&mut out, 0x0001_0000);
    for value in [800i16, -200, 0] {
        be16(&mut out, value as u16);
    }
    be16(&mut out, max_advance);
    for value in [0i16, 0, max_advance as i16] {
        be16(&mut out, value as u16);
    }
    be16(&mut out, 1);
    be16(&mut out, 0);
    be16(&mut out, 0);
    out.extend_from_slice(&[0; 8]);
    be16(&mut out, 0);
    be16(&mut out, glyphs);
    assert_eq!(out.len(), 36);
    out
}

fn maxp(glyphs: u16, has_outlines: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    be32(&mut out, 0x0001_0000);
    be16(&mut out, glyphs);
    be16(&mut out, if has_outlines { 4 } else { 0 });
    be16(&mut out, if has_outlines { 1 } else { 0 });
    out.extend_from_slice(&[0; 22]);
    assert_eq!(out.len(), 32);
    out
}

fn hmtx(glyphs: &[(char, u16, Option<[i16; 4]>)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 * (glyphs.len() + 1));
    be16(&mut out, 500);
    be16(&mut out, 0);
    for &(_, advance, rect) in glyphs {
        be16(&mut out, advance);
        be16(&mut out, rect.map_or(0, |r| r[0]) as u16);
    }
    out
}

/// Returns `(glyf, loca)` in short `loca` format for `.notdef` followed by `glyphs`.
fn glyf_and_loca(glyphs: &[(char, u16, Option<[i16; 4]>)]) -> (Vec<u8>, Vec<u8>) {
    let mut glyf = Vec::new();
    let mut loca = Vec::with_capacity(2 * (glyphs.len() + 2));
    // `.notdef` is empty.
    be16(&mut loca, 0);
    be16(&mut loca, 0);
    for &(_, _, rect) in glyphs {
        if let Some([x0, y0, x1, y1]) = rect {
            be16(&mut glyf, 1);
            for v in [x0, y0, x1, y1] {
                be16(&mut glyf, v as u16);
            }
            be16(&mut glyf, 3);
            be16(&mut glyf, 0);
            glyf.extend_from_slice(&[0x01; 4]);
            for dx in [x0, 0, x1 - x0, 0] {
                be16(&mut glyf, dx as u16);
            }
            for dy in [y0, y1 - y0, 0, y0 - y1] {
                be16(&mut glyf, dy as u16);
            }
        }
        be16(&mut loca, (glyf.len() / 2) as u16);
    }
    (glyf, loca)
}

/// `cmap` table: one format 4 Windows BMP subtable mapping `chars` to glyphs 1 onward, and with
/// characters past the BMP a format 12 subtable of all of them.
fn cmap(chars: &[char]) -> Vec<u8> {
    let mut all: Vec<u32> = chars.iter().map(|&c| c as u32).collect();
    all.sort_unstable();
    // Glyphs are in code point order, so those of the BMP come first.
    let chars: Vec<u16> = all.iter().filter_map(|&c| u16::try_from(c).ok()).collect();
    // One segment per character, then the required 0xFFFF segment.
    let segments = chars.len() as u16 + 1;
    let search = 2 * (1u16 << (15 - segments.leading_zeros()));
    let mut table = Vec::new();
    be16(&mut table, 4);
    be16(&mut table, 16 + 8 * segments);
    be16(&mut table, 0);
    be16(&mut table, 2 * segments);
    be16(&mut table, search);
    be16(&mut table, (search / 2).trailing_zeros() as u16);
    be16(&mut table, 2 * segments - search);
    for &c in &chars {
        be16(&mut table, c);
    }
    be16(&mut table, 0xFFFF);
    be16(&mut table, 0);
    for &c in &chars {
        be16(&mut table, c);
    }
    be16(&mut table, 0xFFFF);
    for (glyph, &c) in (1u16..).zip(&chars) {
        be16(&mut table, glyph.wrapping_sub(c));
    }
    be16(&mut table, 1);
    for _ in 0..segments {
        be16(&mut table, 0);
    }

    let full = all.len() > chars.len();
    let records = 1 + u16::from(full);
    let start = 4 + 8 * u32::from(records);
    let mut out = Vec::with_capacity(start as usize + table.len());
    be16(&mut out, 0);
    be16(&mut out, records);
    be16(&mut out, 3);
    be16(&mut out, 1);
    be32(&mut out, start);
    if full {
        // Windows, full Unicode.
        be16(&mut out, 3);
        be16(&mut out, 10);
        be32(&mut out, start + table.len() as u32);
    }
    out.extend_from_slice(&table);
    if full {
        // Format 12: one group per character.
        be16(&mut out, 12);
        be16(&mut out, 0);
        be32(&mut out, 16 + 12 * all.len() as u32);
        be32(&mut out, 0);
        be32(&mut out, all.len() as u32);
        for (glyph, &c) in (1u32..).zip(&all) {
            for value in [c, c, glyph] {
                be32(&mut out, value);
            }
        }
    }
    out
}

/// `name` table with Windows Unicode records.
fn name(names: &Names<'_>) -> Vec<u8> {
    let (family, subfamily) = (names.family, names.subfamily);
    let full = format!("{family} {subfamily}");
    let postscript: String = family.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let postscript = format!("{postscript}-{subfamily}");
    let mut entries = vec![
        (1u16, family),
        (2, subfamily),
        (4, full.as_str()),
        (6, postscript.as_str()),
    ];
    entries.extend(names.typographic_family.map(|family| (16, family)));
    entries.extend(names.typographic_subfamily.map(|subfamily| (17, subfamily)));

    let mut records = Vec::new();
    let mut storage = Vec::new();
    let mut offset = 0u16;
    for &(id, value) in &entries {
        let mut bytes = Vec::new();
        for unit in value.encode_utf16() {
            be16(&mut bytes, unit);
        }
        be16(&mut records, 3);
        be16(&mut records, 1);
        be16(&mut records, 0x0409);
        be16(&mut records, id);
        be16(&mut records, bytes.len() as u16);
        be16(&mut records, offset);
        offset += bytes.len() as u16;
        storage.extend_from_slice(&bytes);
    }

    let mut out = Vec::new();
    be16(&mut out, 0);
    be16(&mut out, entries.len() as u16);
    be16(&mut out, 6 + 12 * entries.len() as u16);
    out.extend_from_slice(&records);
    out.extend_from_slice(&storage);
    out
}

/// `OS/2` table, where fontconfig reads weight and slant.
fn os2(weight: u16, bold: bool, italic: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(96);
    be16(&mut out, 4);
    be16(&mut out, 500);
    be16(&mut out, weight);
    be16(&mut out, 5);
    be16(&mut out, 0);
    for value in [650i16, 600, 0, 75] {
        be16(&mut out, value as u16);
    }
    for value in [650i16, 600, 0, 350] {
        be16(&mut out, value as u16);
    }
    for value in [50i16, 250] {
        be16(&mut out, value as u16);
    }
    be16(&mut out, 0);
    out.extend_from_slice(&[0; 10]);
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(b"CPUI");
    let mut selection = if bold { 0x20 } else { 0 };
    if italic {
        selection |= 0x01;
    }
    if !bold && !italic {
        selection |= 0x40;
    }
    be16(&mut out, selection);
    be16(&mut out, 0xFFFF);
    be16(&mut out, 0);
    for value in [800i16, -200, 0] {
        be16(&mut out, value as u16);
    }
    be16(&mut out, 800);
    be16(&mut out, 200);
    be32(&mut out, 1);
    be32(&mut out, 0);
    be16(&mut out, 500);
    be16(&mut out, 700);
    be16(&mut out, 0);
    be16(&mut out, 32);
    be16(&mut out, 1);
    assert_eq!(out.len(), 96);
    out
}

/// `post` table, version 3 (no glyph names).
fn post() -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    be32(&mut out, 0x0003_0000);
    be32(&mut out, 0);
    be16(&mut out, (-100i16) as u16);
    be16(&mut out, 50);
    be32(&mut out, 0);
    for _ in 0..4 {
        be32(&mut out, 0);
    }
    assert_eq!(out.len(), 32);
    out
}
