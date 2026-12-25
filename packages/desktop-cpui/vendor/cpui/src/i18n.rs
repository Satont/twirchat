//! Translations of the application's own text, written in Fluent files (`.ftl`).
//!
//! Add one file per language to [`Translations`] and [install](Translations::install) them
//! when the app starts. [`t!`](crate::t) then looks text up by message id in the current
//! language. [`Ui::set_language`](crate::Ui::set_language) changes the language, together with
//! the framework's own text.
//!
//! The translations are shared by the whole process.
//!
//! # Examples
//!
//! ```
//! use cpui::i18n::Translations;
//! use cpui::t;
//!
//! Translations::new()
//!     .add("en-US", "save = Save\nfiles = { $count -> \n [one] One file\n *[other] { $count } files\n}")
//!     .add("zh-CN", "save = 保存\nfiles = { $count } 个文件")
//!     .install();
//! cpui::i18n::set_language("en-US");
//! assert_eq!(t!("save").to_string(), "Save");
//! assert_eq!(t!("files", count = 1).to_string(), "One file");
//! cpui::i18n::set_language("zh-CN");
//! assert_eq!(t!("files", count = 3).to_string(), "3 个文件");
//! ```

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{PoisonError, RwLock};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use fluent_langneg::{NegotiationStrategy, negotiate_languages};
use fluent_syntax::ast;
use unic_langid::LanguageIdentifier;

use crate::Locale;

/// The installed translations, `None` until [`Translations::install`].
static CATALOG: RwLock<Option<Catalog>> = RwLock::new(None);
/// Index of the current language in the catalog.
static CURRENT: AtomicUsize = AtomicUsize::new(0);
/// Changes with every installation and change of language, for windows to follow.
static REVISION: AtomicU64 = AtomicU64::new(0);

struct Catalog {
    /// The source language first.
    languages: Vec<Language>,
}

struct Language {
    tag: String,
    bundle: FluentBundle<FluentResource>,
    /// The framework's text for this language, when not a built-in one.
    locale: Option<Locale>,
}

/// The application's translations: one or more Fluent files per language.
///
/// The first language added is the source language. A message missing from another language
/// is taken from it; a message missing from both shows its id.
///
/// # Examples
///
/// ```
/// use cpui::i18n::Translations;
///
/// fn translations() -> Translations {
///     Translations::new()
///         .add("en-US", "save = Save")
///         .add("zh-CN", "save = 保存")
/// }
///
/// // In `main`:
/// translations().install();
///
/// // In a test, so that a missing or broken translation fails the build:
/// assert_eq!(translations().check(), Vec::<String>::new());
/// ```
#[derive(Default)]
pub struct Translations {
    sources: Vec<Source>,
}

struct Source {
    tag: String,
    files: Vec<Cow<'static, str>>,
    locale: Option<Locale>,
}

impl Translations {
    /// No translations yet.
    pub fn new() -> Translations {
        Translations::default()
    }

    /// Adds a Fluent file for the language `tag`, such as `"en-US"` or `"zh-CN"`. A language
    /// may have several files; their messages are combined. Embed the files in the program
    /// with `include_str!`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::i18n::Translations;
    ///
    /// let translations = Translations::new()
    ///     .add("en-US", "save = Save")
    ///     .add("en-US", "open = Open")
    ///     .add("zh-CN", "save = 保存\nopen = 打开");
    /// assert!(translations.check().is_empty());
    /// ```
    pub fn add(mut self, tag: &str, file: impl Into<Cow<'static, str>>) -> Translations {
        let file = file.into();
        match self.sources.iter_mut().find(|s| s.tag.eq_ignore_ascii_case(tag)) {
            Some(source) => source.files.push(file),
            None => self.sources.push(Source {
                tag: tag.to_owned(),
                files: vec![file],
                locale: None,
            }),
        }
        self
    }

    /// Sets the framework's own text for the language `tag`, for a language without a
    /// built-in [`Locale`]. Built-in languages need nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Locale;
    /// use cpui::i18n::Translations;
    ///
    /// let mut german = Locale::en();
    /// german.cancel = "Abbrechen";
    /// let translations = Translations::new()
    ///     .add("en-US", "save = Save")
    ///     .add("de-DE", "save = Speichern")
    ///     .locale("de-DE", german);
    /// ```
    pub fn locale(mut self, tag: &str, locale: Locale) -> Translations {
        if let Some(source) = self.sources.iter_mut().find(|s| s.tag.eq_ignore_ascii_case(tag)) {
            source.locale = Some(locale);
        }
        self
    }

    /// Returns the problems in the translations, one line each, or nothing: files that do
    /// not parse, messages and attributes that a language lacks or that the source language
    /// lacks, and messages whose variables differ from the source language's.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::i18n::Translations;
    ///
    /// let problems = Translations::new()
    ///     .add("en-US", "save = Save\nopen = Open")
    ///     .add("zh-CN", "save = 保存")
    ///     .check();
    /// assert_eq!(problems, ["zh-CN: open is missing"]);
    /// ```
    pub fn check(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut messages = Vec::new();
        for source in &self.sources {
            let mut found = Messages::default();
            for file in &source.files {
                let resource = match FluentResource::try_new(file.to_string()) {
                    Ok(resource) => resource,
                    Err((resource, errors)) => {
                        for error in errors {
                            let line = file[..error.pos.start.min(file.len())].lines().count();
                            problems.push(format!(
                                "{}: line {}: {}",
                                source.tag,
                                line.max(1),
                                error
                            ));
                        }
                        resource
                    }
                };
                found.read(&resource);
            }
            messages.push(found);
        }
        let Some((first, others)) = messages.split_first() else {
            return problems;
        };
        let source = &self.sources[0].tag;
        for (language, found) in self.sources[1..].iter().zip(others) {
            let tag = &language.tag;
            for id in first.ids.difference(&found.ids) {
                problems.push(format!("{tag}: {id} is missing"));
            }
            for id in found.ids.difference(&first.ids) {
                problems.push(format!("{tag}: {id} is not in {source}"));
            }
            for (id, variables) in &found.variables {
                let expected = first.variables.iter().find(|(other, _)| other == id);
                if let Some((_, expected)) = expected
                    && expected != variables
                {
                    problems.push(format!(
                        "{tag}: {id} uses {}, {source} uses {}",
                        list(variables),
                        list(expected)
                    ));
                }
            }
        }
        problems
    }

    /// Makes these the translations of the whole process, replacing any installed before, and
    /// chooses the first of the user's [preferred languages](crate::preferred_languages) that
    /// they include, or the source language.
    ///
    /// Problems in the files do not stop the installation: what parses is used.
    /// [`check`](Translations::check) reports them.
    pub fn install(self) {
        let languages: Vec<Language> = self
            .sources
            .into_iter()
            .map(|source| {
                let id = source.tag.parse().unwrap_or_default();
                let mut bundle = FluentBundle::new_concurrent(vec![id]);
                // Isolation marks around arguments would end up in copied text.
                bundle.set_use_isolating(false);
                for file in source.files {
                    let resource = match FluentResource::try_new(file.into_owned()) {
                        Ok(resource) | Err((resource, _)) => resource,
                    };
                    bundle.add_resource_overriding(resource);
                }
                Language {
                    tag: source.tag,
                    bundle,
                    locale: source.locale,
                }
            })
            .collect();
        let preferred = choose(&languages, &crate::preferred_languages()).unwrap_or(0);
        *CATALOG.write().unwrap_or_else(PoisonError::into_inner) = Some(Catalog { languages });
        CURRENT.store(preferred, Ordering::Relaxed);
        REVISION.fetch_add(1, Ordering::Release);
    }
}

/// The messages of one language: ids with `message.attribute` for attributes, and the
/// variables each message uses.
#[derive(Default)]
struct Messages {
    ids: BTreeSet<String>,
    variables: Vec<(String, BTreeSet<String>)>,
}

impl Messages {
    fn read(&mut self, resource: &FluentResource) {
        for entry in resource.entries() {
            let ast::Entry::Message(message) = entry else {
                continue;
            };
            let name = message.id.name;
            let mut variables = BTreeSet::new();
            if let Some(value) = &message.value {
                self.ids.insert(name.to_owned());
                pattern_variables(value, &mut variables);
            }
            for attribute in &message.attributes {
                let id = format!("{name}.{}", attribute.id.name);
                let mut own = BTreeSet::new();
                pattern_variables(&attribute.value, &mut own);
                self.variables.push((id.clone(), own));
                self.ids.insert(id);
            }
            self.variables.push((name.to_owned(), variables));
        }
    }
}

fn pattern_variables(pattern: &ast::Pattern<&str>, out: &mut BTreeSet<String>) {
    for element in &pattern.elements {
        if let ast::PatternElement::Placeable { expression } = element {
            expression_variables(expression, out);
        }
    }
}

fn expression_variables(expression: &ast::Expression<&str>, out: &mut BTreeSet<String>) {
    match expression {
        ast::Expression::Inline(inline) => inline_variables(inline, out),
        ast::Expression::Select { selector, variants } => {
            inline_variables(selector, out);
            for variant in variants {
                pattern_variables(&variant.value, out);
            }
        }
    }
}

fn inline_variables(expression: &ast::InlineExpression<&str>, out: &mut BTreeSet<String>) {
    match expression {
        ast::InlineExpression::VariableReference { id } => {
            out.insert(id.name.to_owned());
        }
        ast::InlineExpression::FunctionReference { arguments, .. } => {
            for argument in &arguments.positional {
                inline_variables(argument, out);
            }
            for argument in &arguments.named {
                inline_variables(&argument.value, out);
            }
        }
        ast::InlineExpression::Placeable { expression } => expression_variables(expression, out),
        _ => {}
    }
}

fn list(variables: &BTreeSet<String>) -> String {
    if variables.is_empty() {
        return "no variables".to_owned();
    }
    let names: Vec<String> = variables.iter().map(|v| format!("${v}")).collect();
    names.join(", ")
}

/// Index of the language that best matches `requested`, in its order of preference.
fn choose(languages: &[Language], requested: &[impl AsRef<str>]) -> Option<usize> {
    let available: Vec<LanguageIdentifier> =
        languages.iter().map(|l| l.tag.parse().unwrap_or_default()).collect();
    let requested: Vec<LanguageIdentifier> =
        requested.iter().filter_map(|tag| tag.as_ref().parse().ok()).collect();
    let chosen = negotiate_languages(&requested, &available, None, NegotiationStrategy::Lookup);
    let chosen = chosen.first()?;
    available.iter().position(|id| &id == chosen)
}

/// Returns the current language's tag, or `None` before [`Translations::install`].
///
/// # Examples
///
/// ```
/// use cpui::i18n::Translations;
///
/// Translations::new().add("en-US", "save = Save").install();
/// assert_eq!(cpui::i18n::language().as_deref(), Some("en-US"));
/// ```
pub fn language() -> Option<String> {
    let catalog = CATALOG.read().unwrap_or_else(PoisonError::into_inner);
    let languages = &catalog.as_ref()?.languages;
    let current = languages.get(CURRENT.load(Ordering::Relaxed))?;
    Some(current.tag.clone())
}

/// Returns the tags of the installed languages, the source language first: the choices for a
/// language setting.
pub fn languages() -> Vec<String> {
    let catalog = CATALOG.read().unwrap_or_else(PoisonError::into_inner);
    let languages = catalog.as_ref().map(|c| c.languages.as_slice()).unwrap_or_default();
    languages.iter().map(|l| l.tag.clone()).collect()
}

/// Switches to the installed language that best matches `tag`, and returns whether one did.
/// Prefer [`Ui::set_language`](crate::Ui::set_language) inside an app, which also switches
/// the framework's text and redraws every window.
pub fn set_language(tag: &str) -> bool {
    let catalog = CATALOG.read().unwrap_or_else(PoisonError::into_inner);
    let Some(catalog) = catalog.as_ref() else {
        return false;
    };
    let Some(index) = choose(&catalog.languages, &[tag]) else {
        return false;
    };
    if CURRENT.swap(index, Ordering::Relaxed) != index {
        REVISION.fetch_add(1, Ordering::Release);
    }
    true
}

/// The framework's text for the current language, if translations are installed and changed
/// since `seen`.
pub(crate) fn locale_since(seen: &mut u64) -> Option<Locale> {
    let revision = REVISION.load(Ordering::Acquire);
    if revision == *seen {
        return None;
    }
    *seen = revision;
    current_locale()
}

/// The framework's text for the current language.
pub(crate) fn current_locale() -> Option<Locale> {
    let catalog = CATALOG.read().unwrap_or_else(PoisonError::into_inner);
    let language = catalog.as_ref()?.languages.get(CURRENT.load(Ordering::Relaxed))?;
    let locale = language.locale.or_else(|| Locale::for_language(&language.tag));
    Some(locale.unwrap_or_default())
}

/// A message to display: what [`t!`](crate::t) returns. It looks the text up when displayed,
/// in the current language, so widgets show it without an intermediate `String`.
pub struct Message<'a> {
    id: &'a str,
    args: Option<FluentArgs<'a>>,
}

/// The value of a message argument: a number, which also selects plural forms, or text.
pub struct Arg<'a>(FluentValue<'a>);

macro_rules! numbers {
    ($($n:ty),*) => {$(
        impl From<$n> for Arg<'_> {
            fn from(n: $n) -> Self {
                Arg(FluentValue::from(n))
            }
        }
    )*};
}
numbers!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64);

impl<'a> From<&'a str> for Arg<'a> {
    fn from(text: &'a str) -> Self {
        Arg(FluentValue::from(text))
    }
}

impl<'a> From<&'a String> for Arg<'a> {
    fn from(text: &'a String) -> Self {
        Arg(FluentValue::from(text.as_str()))
    }
}

impl From<String> for Arg<'_> {
    fn from(text: String) -> Self {
        Arg(FluentValue::from(text))
    }
}

impl<'a> Message<'a> {
    /// The message `id`; `"message.attribute"` selects an attribute.
    pub fn new(id: &'a str) -> Message<'a> {
        Message { id, args: None }
    }

    /// Adds the argument `$name`.
    pub fn arg(mut self, name: &'a str, value: impl Into<Arg<'a>>) -> Message<'a> {
        self.args.get_or_insert_with(FluentArgs::new).set(name, value.into().0);
        self
    }
}

impl fmt::Display for Message<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let catalog = CATALOG.read().unwrap_or_else(PoisonError::into_inner);
        let Some(catalog) = catalog.as_ref() else {
            return f.write_str(self.id);
        };
        let (name, attribute) = match self.id.split_once('.') {
            Some((name, attribute)) => (name, Some(attribute)),
            None => (self.id, None),
        };
        let current = CURRENT.load(Ordering::Relaxed);
        // The current language, then the source language.
        for language in [current, 0].map(|i| catalog.languages.get(i)) {
            let Some(bundle) = language.map(|l| &l.bundle) else {
                continue;
            };
            let Some(message) = bundle.get_message(name) else {
                continue;
            };
            let pattern = match attribute {
                Some(attribute) => message.get_attribute(attribute).map(|a| a.value()),
                None => message.value(),
            };
            if let Some(pattern) = pattern {
                // Errors, such as a missing argument, leave a placeholder in the text.
                let mut errors = Vec::new();
                return bundle.write_pattern(f, pattern, self.args.as_ref(), &mut errors);
            }
        }
        f.write_str(self.id)
    }
}

impl fmt::Debug for Message<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Message").field("id", &self.id).finish_non_exhaustive()
    }
}
