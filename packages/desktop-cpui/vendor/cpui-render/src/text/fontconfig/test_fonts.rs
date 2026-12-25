//! An isolated fontconfig environment for tests, with generated minimal fonts.
//!
//! The configuration is fixed at first initialization, so such tests rerun themselves in a child
//! process with `FONTCONFIG_FILE` set. The parent writes the files and reports the child's result.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::text::test_font::{collection, font, font_covering};

/// Temporary directory passed to the child.
const DIR_ENV: &str = "CPUI_TEST_FONTCONFIG_DIR";
/// The same for the configuration without fonts.
const EMPTY_ENV: &str = "CPUI_TEST_EMPTY_FONTCONFIG_DIR";

pub(crate) const DEFAULT: &str = "Cpui Default";
pub(crate) const TARGET: &str = "Cpui Target";
pub(crate) const STYLE: &str = "Cpui Style";
pub(crate) const ITALIC: &str = "Cpui Italic";
pub(crate) const LITERAL: &str = "Cpui Literal:Test,Back\\slash=A";
pub(crate) const OPTION: &str = "-Cpui Option";
/// Excluded by the configuration.
pub(crate) const EXCLUDED: &str = "Cpui Excluded";
/// Family of a `.ttc` collection with regular and bold faces.
pub(crate) const COLLECTION: &str = "Cpui Collection";

/// First of the `monospace` chain: this, [`CHAIN_REPEAT`], [`CHAIN_NEXT`].
pub(crate) const CHAIN_FIRST: &str = "Cpui Chain First";
/// Adds nothing to [`CHAIN_FIRST`], so fallback skips it.
pub(crate) const CHAIN_REPEAT: &str = "Cpui Chain Repeat";
/// Has [`CHAIN_SYMBOL`], which [`CHAIN_FIRST`] lacks.
pub(crate) const CHAIN_NEXT: &str = "Cpui Chain Next";
/// Only in [`CHAIN_NEXT`]; a private-use Nerd Font icon.
pub(crate) const CHAIN_SYMBOL: char = '\u{e62b}';

/// Alias whose target equals the fallback for unknown names.
pub(crate) const ALIAS: &str = "Cpui Alias";
/// Alias of another family.
pub(crate) const OTHER_ALIAS: &str = "Cpui Other Alias";
/// Alias of an uninstalled family; must not resolve to a fallback.
pub(crate) const MISSING_ALIAS: &str = "Cpui Missing Alias";
pub(crate) const MISSING_TARGET: &str = "Cpui Uninstalled Target";

/// An isolated environment; dropping it removes the directory.
pub(crate) struct Isolated {
    dir: PathBuf,
    /// Fallback the configuration gives unknown names.
    fallback: PathBuf,
}

impl Isolated {
    /// Returns the environment in the child. The parent sets it up, reruns the current test and
    /// returns `None`.
    ///
    /// [`STYLE`] is appended to every pattern, so unknown names fall back to its regular face.
    pub(crate) fn new() -> Option<Isolated> {
        let dir = isolated_dir(DIR_ENV, |dir| {
            let fonts = dir.join("fonts");
            std::fs::create_dir_all(&fonts).unwrap();
            std::fs::create_dir_all(dir.join("cache")).unwrap();
            write_fonts(&fonts);
            let config = dir.join("fonts.conf");
            write_config(
                &config,
                dir,
                &[
                    (ALIAS, STYLE),
                    (OTHER_ALIAS, DEFAULT),
                    (MISSING_ALIAS, MISSING_TARGET),
                ],
            )
            .unwrap();
            config
        })?;
        let fallback = dir.join("fonts").join(file_name(STYLE, "Regular"));
        Some(Isolated { dir, fallback })
    }

    pub(crate) fn alias(&self) -> &'static str {
        STYLE
    }

    pub(crate) fn other_alias(&self) -> &'static str {
        DEFAULT
    }

    pub(crate) fn fallback(&self) -> &Path {
        &self.fallback
    }

    pub(crate) fn regular(&self, family: &str) -> PathBuf {
        if family == COLLECTION {
            self.dir.join("fonts").join("collection.ttc")
        } else {
            self.dir.join("fonts").join(file_name(family, "Regular"))
        }
    }

    pub(crate) fn bold(&self, family: &str) -> PathBuf {
        self.dir.join("fonts").join(file_name(family, "Bold"))
    }

    pub(crate) fn italic(&self, family: &str) -> PathBuf {
        self.dir.join("fonts").join(file_name(family, "Italic"))
    }

    pub(crate) fn excluded(&self) -> PathBuf {
        self.dir.join("fonts").join("excluded").join(file_name(EXCLUDED, "Regular"))
    }
}

impl Drop for Isolated {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// An isolated configuration without fonts, so fontconfig returns an empty set.
pub(crate) struct EmptyConfig;

impl EmptyConfig {
    /// Returns the marker in the child; `None` in the parent, as [`Isolated::new`].
    pub(crate) fn new() -> Option<EmptyConfig> {
        isolated_dir(EMPTY_ENV, |dir| {
            std::fs::create_dir_all(dir.join("fonts")).unwrap();
            std::fs::create_dir_all(dir.join("cache")).unwrap();
            let config = dir.join("fonts.conf");
            write_empty_config(&config, dir).unwrap();
            config
        })?;
        Some(EmptyConfig)
    }
}

/// Returns the directory in the child. The parent prepares it, reruns the test and returns
/// `None`; also `None` without libfontconfig.
fn isolated_dir(dir_env: &str, setup: impl FnOnce(&Path) -> PathBuf) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(dir_env) {
        return Some(PathBuf::from(dir));
    }
    // Only the parent needs this check.
    if !super::available() {
        return None;
    }

    let dir = temp_dir();
    let config = setup(&dir);
    // The test thread is named after the test's full path.
    let test = std::thread::current().name().expect("the test thread has a name").to_owned();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test, "--quiet"])
        .env(dir_env, &dir)
        .env("FONTCONFIG_FILE", &config)
        .status()
        .expect("spawn the isolated fontconfig test process");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(status.success(), "isolated fontconfig test failed: {test}");
    None
}

/// Returns a fresh temporary directory path, removing leftovers.
fn temp_dir() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cpui-fontconfig-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn write_fonts(fonts: &Path) {
    for (family, subfamily, weight, italic) in [
        (DEFAULT, "Regular", 400, false),
        (TARGET, "Regular", 400, false),
        (TARGET, "Bold", 700, false),
        (STYLE, "Regular", 400, false),
        (ITALIC, "Regular", 400, false),
        (ITALIC, "Italic", 400, true),
        (LITERAL, "Regular", 400, false),
        (OPTION, "Regular", 400, false),
    ] {
        std::fs::write(
            fonts.join(file_name(family, subfamily)),
            font(family, subfamily, weight, italic),
        )
        .unwrap();
    }
    for (family, chars) in [
        (CHAIN_FIRST, &['a', 'b'][..]),
        (CHAIN_REPEAT, &['a'][..]),
        (CHAIN_NEXT, &['a', CHAIN_SYMBOL][..]),
    ] {
        std::fs::write(
            fonts.join(file_name(family, "Regular")),
            font_covering(family, "Regular", 400, false, chars),
        )
        .unwrap();
    }
    let excluded = fonts.join("excluded");
    std::fs::create_dir_all(&excluded).unwrap();
    std::fs::write(
        excluded.join(file_name(EXCLUDED, "Regular")),
        font(EXCLUDED, "Regular", 400, false),
    )
    .unwrap();
    std::fs::write(
        fonts.join("collection.ttc"),
        collection(&[
            (COLLECTION, "Regular", 400, false),
            (COLLECTION, "Bold", 700, false),
        ]),
    )
    .unwrap();
}

fn write_config(path: &Path, dir: &Path, aliases: &[(&str, &str)]) -> std::io::Result<()> {
    let fonts = xml(&dir.join("fonts").display().to_string());
    let cache = xml(&dir.join("cache").display().to_string());
    let excluded = xml(&dir.join("fonts/excluded/*").display().to_string());
    let mut rules = String::new();
    for (name, target) in aliases {
        rules.push_str(&format!(
            r#"  <alias binding="same">
    <family>{}</family>
    <prefer><family>{}</family></prefer>
  </alias>
"#,
            xml(name),
            xml(target)
        ));
    }
    // A common user setup: `monospace` lists fonts, later ones filling gaps.
    rules.push_str(&format!(
        r#"  <alias>
    <family>monospace</family>
    <prefer><family>{}</family><family>{}</family><family>{}</family></prefer>
  </alias>
"#,
        xml(CHAIN_FIRST),
        xml(CHAIN_REPEAT),
        xml(CHAIN_NEXT)
    ));
    // Rendering rules: a distribution's default, then rules for a family and for small sizes.
    rules.push_str(&format!(
        r#"  <match target="pattern">
    <edit name="rgba" mode="append"><const>none</const></edit>
  </match>
  <match target="font">
    <test name="family"><string>{}</string></test>
    <edit name="rgba" mode="assign"><const>bgr</const></edit>
    <edit name="lcdfilter" mode="assign"><const>lcdlight</const></edit>
  </match>
  <match target="font">
    <test name="family"><string>{}</string></test>
    <edit name="hintstyle" mode="assign"><const>hintnone</const></edit>
  </match>
  <match target="font">
    <test name="pixelsize" compare="less"><double>10</double></test>
    <edit name="antialias" mode="assign"><bool>false</bool></edit>
  </match>
"#,
        xml(TARGET),
        xml(STYLE)
    ));
    // Real configurations append generic fallbacks, which aliases must be told apart from.
    let fallback = xml(STYLE);
    std::fs::write(
        path,
        format!(
            r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <dir>{fonts}</dir>
  <cachedir>{cache}</cachedir>
  <selectfont>
    <rejectfont><glob>{excluded}</glob></rejectfont>
  </selectfont>
{rules}  <match target="pattern">
    <edit name="family" mode="append" binding="weak"><string>{fallback}</string></edit>
  </match>
</fontconfig>
"#
        ),
    )
}

/// Writes a configuration without font directories: `FcFontList` returns an empty set.
fn write_empty_config(path: &Path, dir: &Path) -> std::io::Result<()> {
    let fonts = xml(&dir.join("fonts").display().to_string());
    let cache = xml(&dir.join("cache").display().to_string());
    std::fs::write(
        path,
        format!(
            r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <dir>{fonts}</dir>
  <cachedir>{cache}</cachedir>
</fontconfig>
"#
        ),
    )
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn file_name(family: &str, subfamily: &str) -> String {
    let family: String = family
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{family}-{subfamily}.ttf")
}

/// Writes a minimal regular font to `path`.
pub(crate) fn write_font(path: &Path, family: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, font(family, "Regular", 400, false)).unwrap();
}
