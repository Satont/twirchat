use regex::{Regex, RegexBuilder};

use crate::model::{MessageKind, NormalizedChatMessage};

const MAX_SOURCE_LEN: usize = 8192;
const MAX_TOKENS: usize = 1024;
const MAX_DEPTH: usize = 64;

pub const FILTER_VARIABLES: &[&str] = &[
    "author.badges",
    "author.external_badges",
    "author.color",
    "author.name",
    "author.user_id",
    "author.no_color",
    "author.subbed",
    "author.sub_length",
    "bits.amount",
    "channel.name",
    "channel.watching",
    "channel.live",
    "message.content",
    "message.length",
    "reward.title",
    "reward.cost",
    "reward.id",
    "flags.action",
    "flags.automod",
    "flags.cheer_message",
    "flags.first_message",
    "flags.highlighted",
    "flags.points_redeemed",
    "flags.reply",
    "flags.restricted",
    "flags.monitored",
    "flags.reward_message",
    "flags.shared",
    "flags.sub_message",
    "flags.system_message",
    "flags.whisper",
    "flags.similar",
    "flags.watch_streak",
    "flags.announcement",
    "flags.elevated_message",
    "flags.hype_chat",
    "flags.deleted",
    "flags.follow_message",
    "flags.repeated_message",
    "flags.repeated_messages",
    "flags.webchat_detected",
    "leafyrino.client_detection",
    "moltorino.client_detection",
    "dankerino.client_detection",
    "platform.name",
];

#[derive(Debug, Clone, Default)]
pub struct FilterContext {
    pub channel_name: Option<String>,
    pub channel_live: Option<bool>,
    pub channel_watching: Option<bool>,
    pub highlighted: Option<bool>,
    pub deleted: Option<bool>,
    pub whispered: Option<bool>,
    pub similar: Option<bool>,
    pub external_badges: Vec<String>,
    pub subscription_months: Option<u32>,
    pub reward_cost: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FilterError {
    #[error("filter expression is too long (max {MAX_SOURCE_LEN} chars)")]
    TooLong,
    #[error("filter expression has too many terms (max {MAX_TOKENS})")]
    TooManyTerms,
    #[error("filter expression is nested too deeply (max {MAX_DEPTH})")]
    TooDeep,
    #[error("unclosed string literal at position {0}")]
    UnclosedString(usize),
    #[error("integer literal too large at position {0}")]
    IntegerTooLarge(usize),
    #[error("unexpected character '{ch}' at position {pos}")]
    UnexpectedChar { ch: char, pos: usize },
    #[error("expected '{expected}' at position {pos}")]
    Expected { expected: &'static str, pos: usize },
    #[error("expected value at position {0}")]
    ExpectedValue(usize),
    #[error("unexpected token '{text}' at position {pos}")]
    UnexpectedToken { text: String, pos: usize },
    #[error("unknown filter variable '{0}'")]
    UnknownVariable(String),
    #[error("invalid regex '{pattern}': {message}")]
    InvalidRegex { pattern: String, message: String },
    #[error("type error: {0}")]
    TypeError(&'static str),
}

#[derive(Debug, Clone)]
enum Value {
    Str(String),
    Int(i64),
    Bool(bool),
    Null,
    List(Vec<Value>),
    Regex(Regex),
    Color(String),
    Strings(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueType {
    Str,
    Int,
    Bool,
    List,
    Regex,
    Color,
    Null,
}

#[derive(Debug, Clone)]
enum TokenKind {
    Value(Value),
    Identifier(String),
    Operator,
    End,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    text: String,
    at: usize,
}

#[derive(Debug, Clone)]
enum Expr {
    Literal(Value),
    Identifier(String),
    UnaryNot(Box<Expr>),
    List(Vec<Expr>),
    Binary {
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },
}

#[derive(Debug, Clone)]
pub struct CompiledFilter {
    root: Expr,
}

impl CompiledFilter {
    pub fn compile(source: &str) -> Result<Self, FilterError> {
        let tokens = tokenize(source)?;
        let mut parser = Parser {
            tokens,
            index: 0,
            depth: 0,
        };
        let root = parser.parse()?;
        if return_type(&root)? != ValueType::Bool {
            return Err(FilterError::TypeError(
                "filter expression must evaluate to a boolean",
            ));
        }
        Ok(Self { root })
    }

    pub fn matches(&self, message: &NormalizedChatMessage, ctx: &FilterContext) -> bool {
        matches!(eval(&self.root, message, ctx), Value::Bool(true))
    }
}

pub fn compile_linear_regex(pattern: &str, case_insensitive: bool) -> Result<Regex, FilterError> {
    RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .size_limit(1 << 20)
        .dfa_size_limit(1 << 20)
        .build()
        .map_err(|e| FilterError::InvalidRegex {
            pattern: pattern.to_string(),
            message: e.to_string(),
        })
}

fn tokenize(source: &str) -> Result<Vec<Token>, FilterError> {
    if source.len() > MAX_SOURCE_LEN {
        return Err(FilterError::TooLong);
    }
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;

    while i < source.len() {
        if tokens.len() >= MAX_TOKENS {
            return Err(FilterError::TooManyTerms);
        }
        let ch = source[i..].chars().next().unwrap_or('\0');
        if ch.is_whitespace() {
            i += ch.len_utf8();
            continue;
        }
        let at = i;
        let rest = &source[i..];

        // String or regex literals: "...", r"...", ri"..."
        let regex_prefix: Option<bool> = if rest.starts_with("ri\"") {
            i += 3;
            Some(true)
        } else if rest.starts_with("r\"") {
            i += 2;
            Some(false)
        } else if ch == '"' {
            i += 1;
            None
        } else {
            // Not a literal — handle below.
            let _ = ();
            None
        };

        if ch == '"' || rest.starts_with("r\"") || rest.starts_with("ri\"") {
            let mut text = String::new();
            let mut closed = false;
            while i < source.len() {
                let next = source[i..].chars().next().unwrap_or('\0');
                i += next.len_utf8();
                if next == '"' {
                    closed = true;
                    break;
                }
                if next == '\\' && i < source.len() {
                    let escaped = source[i..].chars().next().unwrap_or('\0');
                    i += escaped.len_utf8();
                    if regex_prefix.is_some() {
                        if escaped == '"' {
                            text.push('"');
                        } else {
                            text.push('\\');
                            text.push(escaped);
                        }
                    } else {
                        match escaped {
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            'r' => text.push('\r'),
                            other => text.push(other),
                        }
                    }
                } else {
                    text.push(next);
                }
            }
            if !closed {
                return Err(FilterError::UnclosedString(at + 1));
            }
            let val = match regex_prefix {
                Some(case_insensitive) => {
                    Value::Regex(compile_linear_regex(&text, case_insensitive)?)
                }
                None => Value::Str(text.clone()),
            };
            tokens.push(Token {
                kind: TokenKind::Value(val),
                text,
                at,
            });
            continue;
        }

        // Integer literal
        if ch.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let num_str = &source[start..i];
            let value = num_str
                .parse::<i64>()
                .map_err(|_| FilterError::IntegerTooLarge(start + 1))?;
            tokens.push(Token {
                kind: TokenKind::Value(Value::Int(value)),
                text: num_str.to_string(),
                at,
            });
            continue;
        }

        // Identifier or keyword operator
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            let ident = &source[start..i];
            let kind = if matches!(ident, "contains" | "startswith" | "endswith" | "match") {
                TokenKind::Operator
            } else {
                TokenKind::Identifier(ident.to_string())
            };
            tokens.push(Token {
                kind,
                text: ident.to_string(),
                at,
            });
            continue;
        }

        // Multi-char & single-char operators
        const OPS: &[&str] = &[
            "&&", "||", "==", "!=", "<=", ">=", "<", ">", "!", "+", "-", "*", "/", "%", "(", ")",
            "{", "}", ",",
        ];
        if let Some(op) = OPS.iter().find(|&&op| rest.starts_with(op)) {
            i += op.len();
            tokens.push(Token {
                kind: TokenKind::Operator,
                text: (*op).to_string(),
                at,
            });
            continue;
        }

        return Err(FilterError::UnexpectedChar { ch, pos: i + 1 });
    }

    tokens.push(Token {
        kind: TokenKind::End,
        text: String::new(),
        at: source.len(),
    });
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.index]
    }

    fn take(&mut self, text: &str) -> bool {
        if self.peek().text == text {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: &'static str) -> Result<(), FilterError> {
        if self.take(expected) {
            Ok(())
        } else {
            Err(FilterError::Expected {
                expected,
                pos: self.peek().at + 1,
            })
        }
    }

    fn parse(&mut self) -> Result<Expr, FilterError> {
        let expr = self.parse_or()?;
        if !matches!(self.peek().kind, TokenKind::End) {
            return Err(FilterError::UnexpectedToken {
                text: self.peek().text.clone(),
                pos: self.peek().at + 1,
            });
        }
        Ok(expr)
    }

    fn parse_or(&mut self) -> Result<Expr, FilterError> {
        let mut left = self.parse_and()?;
        while self.take("||") {
            let right = self.parse_and()?;
            left = Expr::Binary {
                op: "||".to_string(),
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, FilterError> {
        let mut left = self.parse_unary()?;
        while self.take("&&") {
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op: "&&".to_string(),
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, FilterError> {
        if !self.take("!") {
            return self.parse_condition();
        }
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(FilterError::TooDeep);
        }
        let inner = self.parse_unary();
        self.depth -= 1;
        Ok(Expr::UnaryNot(Box::new(inner?)))
    }

    fn parse_condition(&mut self) -> Result<Expr, FilterError> {
        let mut left = self.parse_arithmetic()?;
        if matches!(
            self.peek().text.as_str(),
            "==" | "!="
                | "<"
                | "<="
                | ">"
                | ">="
                | "contains"
                | "startswith"
                | "endswith"
                | "match"
        ) {
            let op = self.tokens[self.index].text.clone();
            self.index += 1;
            let right = self.parse_arithmetic()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_arithmetic(&mut self) -> Result<Expr, FilterError> {
        let mut left = self.parse_primary()?;
        while matches!(self.peek().text.as_str(), "+" | "-" | "*" | "/" | "%") {
            let op = self.tokens[self.index].text.clone();
            self.index += 1;
            let right = self.parse_primary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_primary(&mut self) -> Result<Expr, FilterError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(FilterError::TooDeep);
        }
        let res = (|| {
            if self.take("(") {
                let expr = self.parse_or()?;
                self.expect(")")?;
                return Ok(expr);
            }
            if self.take("{") {
                let mut items = Vec::new();
                if !self.take("}") {
                    loop {
                        items.push(self.parse_or()?);
                        if !self.take(",") {
                            break;
                        }
                    }
                    self.expect("}")?;
                }
                return Ok(Expr::List(items));
            }
            let tok = self.tokens[self.index].clone();
            self.index += 1;
            match tok.kind {
                TokenKind::Value(val) => Ok(Expr::Literal(val)),
                TokenKind::Identifier(name) => {
                    if !FILTER_VARIABLES.contains(&name.as_str()) {
                        return Err(FilterError::UnknownVariable(name));
                    }
                    Ok(Expr::Identifier(name))
                }
                TokenKind::Operator | TokenKind::End => Err(FilterError::ExpectedValue(tok.at + 1)),
            }
        })();
        self.depth -= 1;
        res
    }
}

fn return_type(expr: &Expr) -> Result<ValueType, FilterError> {
    match expr {
        Expr::Literal(val) => Ok(match val {
            Value::Str(_) => ValueType::Str,
            Value::Int(_) => ValueType::Int,
            Value::Bool(_) => ValueType::Bool,
            Value::Null => ValueType::Null,
            Value::List(_) | Value::Strings(_) => ValueType::List,
            Value::Regex(_) => ValueType::Regex,
            Value::Color(_) => ValueType::Color,
        }),
        Expr::List(items) => {
            for item in items {
                let _ = return_type(item)?;
            }
            Ok(ValueType::List)
        }
        Expr::Identifier(name) => {
            if name.starts_with("flags.")
                || matches!(
                    name.as_str(),
                    "author.no_color" | "author.subbed" | "channel.watching" | "channel.live"
                )
            {
                Ok(ValueType::Bool)
            } else if matches!(
                name.as_str(),
                "message.length" | "bits.amount" | "reward.cost" | "author.sub_length"
            ) {
                Ok(ValueType::Int)
            } else if matches!(name.as_str(), "author.badges" | "author.external_badges") {
                Ok(ValueType::List)
            } else if name == "author.color" {
                Ok(ValueType::Color)
            } else {
                Ok(ValueType::Str)
            }
        }
        Expr::UnaryNot(inner) => {
            if return_type(inner)? != ValueType::Bool {
                return Err(FilterError::TypeError(
                    "negation requires a boolean operand",
                ));
            }
            Ok(ValueType::Bool)
        }
        Expr::Binary { op, left, right } => {
            let lt = return_type(left)?;
            let rt = return_type(right)?;
            match op.as_str() {
                "&&" | "||" => {
                    if lt != ValueType::Bool || rt != ValueType::Bool {
                        return Err(FilterError::TypeError(
                            "logical operators require boolean operands",
                        ));
                    }
                    Ok(ValueType::Bool)
                }
                "==" | "!=" => Ok(ValueType::Bool),
                "<" | "<=" | ">" | ">=" => {
                    if lt != ValueType::Int || rt != ValueType::Int {
                        return Err(FilterError::TypeError(
                            "ordered comparisons require integer operands",
                        ));
                    }
                    Ok(ValueType::Bool)
                }
                "contains" | "startswith" | "endswith" => {
                    if lt != ValueType::List && !(lt == ValueType::Str && rt == ValueType::Str) {
                        return Err(FilterError::TypeError(
                            "contains/startswith/endswith require a list or two strings",
                        ));
                    }
                    Ok(ValueType::Bool)
                }
                "match" => {
                    if lt != ValueType::Str {
                        return Err(FilterError::TypeError(
                            "match requires a string left operand",
                        ));
                    }
                    if rt == ValueType::Regex {
                        return Ok(ValueType::Bool);
                    }
                    if let Expr::List(items) = right.as_ref()
                        && items.len() == 2
                        && return_type(&items[0])? == ValueType::Regex
                        && return_type(&items[1])? == ValueType::Int
                    {
                        return Ok(ValueType::Str);
                    }
                    Err(FilterError::TypeError(
                        "match requires a regex or { regex, group_index } right operand",
                    ))
                }
                "+" if lt == ValueType::Str => Ok(ValueType::Str),
                "+" | "-" | "*" | "/" | "%" => {
                    if lt != ValueType::Int || rt != ValueType::Int {
                        return Err(FilterError::TypeError(
                            "arithmetic operators require integer operands",
                        ));
                    }
                    Ok(ValueType::Int)
                }
                _ => Err(FilterError::TypeError("unknown operator")),
            }
        }
    }
}

fn read_variable(name: &str, m: &NormalizedChatMessage, c: &FilterContext) -> Value {
    let meta = m.metadata.as_ref();
    let flag = |key: &str| -> bool {
        meta.and_then(|md| md.flags.as_ref())
            .and_then(|f| f.get(key))
            .copied()
            .unwrap_or(false)
    };

    match name {
        "author.badges" => Value::Strings(
            m.author
                .badges
                .iter()
                .map(|b| b.badge_type.clone())
                .collect(),
        ),
        "author.external_badges" => Value::Strings(c.external_badges.clone()),
        "author.color" => Value::Color(
            m.author
                .color
                .as_deref()
                .map(str::to_lowercase)
                .unwrap_or_default(),
        ),
        "author.name" => Value::Str(
            m.author
                .username
                .clone()
                .unwrap_or_else(|| m.author.display_name.clone()),
        ),
        "author.user_id" => Value::Str(m.author.id.clone()),
        "author.no_color" => Value::Bool(m.author.color.is_none()),
        "author.subbed" => Value::Bool(
            m.author
                .badges
                .iter()
                .any(|b| b.badge_type == "subscriber" || b.badge_type == "founder"),
        ),
        "author.sub_length" => Value::Int(i64::from(
            c.subscription_months
                .or_else(|| meta.and_then(|md| md.subscription_months))
                .unwrap_or(0),
        )),
        "bits.amount" => Value::Int(meta.and_then(|md| md.bits).unwrap_or(0) as i64),
        "channel.name" => Value::Str(
            c.channel_name
                .clone()
                .unwrap_or_else(|| m.channel_id.clone()),
        ),
        "channel.watching" => Value::Bool(c.channel_watching.unwrap_or(false)),
        "channel.live" => Value::Bool(c.channel_live.unwrap_or(false)),
        "platform.name" => Value::Str(m.platform.as_str().to_string()),
        "message.content" => Value::Str(m.text.clone()),
        "message.length" => Value::Int(m.text.chars().count() as i64),
        "reward.title" => Value::Str(
            meta.and_then(|md| md.reward_title.clone())
                .unwrap_or_default(),
        ),
        "reward.cost" => Value::Int(
            c.reward_cost
                .or_else(|| meta.and_then(|md| md.reward_cost))
                .unwrap_or(0) as i64,
        ),
        "reward.id" => Value::Str(meta.and_then(|md| md.reward_id.clone()).unwrap_or_default()),
        "flags.action" => Value::Bool(m.kind == MessageKind::Action),
        "flags.cheer_message" => Value::Bool(meta.and_then(|md| md.bits).unwrap_or(0) > 0),
        "flags.first_message" => Value::Bool(
            meta.and_then(|md| md.first_message)
                .unwrap_or_else(|| flag("first_message")),
        ),
        "flags.highlighted" => Value::Bool(
            c.highlighted
                .or_else(|| meta.and_then(|md| md.highlighted))
                .unwrap_or_else(|| flag("highlighted")),
        ),
        "flags.points_redeemed" | "flags.reward_message" => {
            Value::Bool(meta.and_then(|md| md.reward_id.as_ref()).is_some())
        }
        "flags.reply" => Value::Bool(m.reply.is_some()),
        "flags.shared" => Value::Bool(meta.and_then(|md| md.shared_chat.as_ref()).is_some()),
        "flags.system_message" => Value::Bool(m.kind == MessageKind::System),
        "flags.whisper" => Value::Bool(c.whispered.unwrap_or_else(|| flag("whisper"))),
        "flags.similar" => Value::Bool(c.similar.unwrap_or_else(|| flag("similar"))),
        "flags.announcement" => Value::Bool(
            meta.and_then(|md| md.announcement.as_ref()).is_some() || flag("announcement"),
        ),
        "flags.deleted" => Value::Bool(c.deleted.unwrap_or_else(|| flag("deleted"))),
        "leafyrino.client_detection"
        | "moltorino.client_detection"
        | "dankerino.client_detection" => Value::Str(
            meta.and_then(|md| md.client_detection.clone())
                .unwrap_or_default(),
        ),
        "flags.repeated_message" | "flags.repeated_messages" => {
            Value::Bool(flag("repeated_message") || flag("repeated_messages"))
        }
        other => {
            if let Some(flag_name) = other.strip_prefix("flags.") {
                Value::Bool(flag(flag_name))
            } else {
                Value::Bool(false)
            }
        }
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Color(c) => c.clone(),
        Value::Null => "null".to_string(),
        Value::List(_) | Value::Strings(_) | Value::Regex(_) => String::new(),
    }
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Strings(xs), other) => {
            let list = Value::List(xs.iter().cloned().map(Value::Str).collect());
            values_equal(&list, other)
        }
        (other, Value::Strings(ys)) => {
            let list = Value::List(ys.iter().cloned().map(Value::Str).collect());
            values_equal(other, &list)
        }
        (Value::Color(c), Value::Str(s)) | (Value::Str(s), Value::Color(c)) => {
            c.eq_ignore_ascii_case(s)
        }
        (Value::Color(c1), Value::Color(c2)) => c1.eq_ignore_ascii_case(c2),
        (Value::List(xs), Value::List(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys.iter()).all(|(x, y)| values_equal(x, y))
        }
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, Value::Null) => true,
        _ => false,
    }
}

fn compare_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Str(s), Value::Str(other)) => s.to_lowercase() == other.to_lowercase(),
        (Value::Str(s), Value::Int(n)) => s.to_lowercase() == n.to_string(),
        (Value::Str(s), Value::Bool(flag)) => s.to_lowercase() == flag.to_string(),
        (Value::Int(n), Value::Str(s)) => s.trim().parse::<i64>().is_ok_and(|parsed| parsed == *n),
        (Value::Bool(flag), Value::Int(n)) => *flag == (*n != 0),
        (Value::Bool(flag), Value::Str(s)) => {
            let low = s.to_lowercase();
            let truthy = !matches!(low.as_str(), "" | "0" | "false");
            *flag == truthy
        }
        _ => values_equal(a, b),
    }
}

fn slice_max_chars(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

fn eval(expr: &Expr, m: &NormalizedChatMessage, c: &FilterContext) -> Value {
    match expr {
        Expr::Literal(v) => v.clone(),
        Expr::Identifier(name) => read_variable(name, m, c),
        Expr::List(items) => Value::List(items.iter().map(|i| eval(i, m, c)).collect()),
        Expr::UnaryNot(inner) => Value::Bool(matches!(eval(inner, m, c), Value::Bool(false))),
        Expr::Binary { op, left, right } => {
            let a = eval(left, m, c);
            if op == "&&" {
                return Value::Bool(
                    matches!(a, Value::Bool(true))
                        && matches!(eval(right, m, c), Value::Bool(true)),
                );
            }
            if op == "||" {
                return Value::Bool(
                    matches!(a, Value::Bool(true))
                        || matches!(eval(right, m, c), Value::Bool(true)),
                );
            }
            let b = eval(right, m, c);
            match op.as_str() {
                "==" => Value::Bool(compare_equal(&a, &b)),
                "!=" => Value::Bool(!compare_equal(&a, &b)),
                "<" => Value::Bool(matches!((a, b), (Value::Int(x), Value::Int(y)) if x < y)),
                "<=" => Value::Bool(matches!((a, b), (Value::Int(x), Value::Int(y)) if x <= y)),
                ">" => Value::Bool(matches!((a, b), (Value::Int(x), Value::Int(y)) if x > y)),
                ">=" => Value::Bool(matches!((a, b), (Value::Int(x), Value::Int(y)) if x >= y)),
                "contains" => match (&a, &b) {
                    (Value::Str(hay), Value::Str(needle)) => {
                        Value::Bool(hay.to_lowercase().contains(&needle.to_lowercase()))
                    }
                    (Value::Strings(xs), Value::Str(needle)) => {
                        let low = needle.to_lowercase();
                        Value::Bool(xs.iter().any(|x| x.to_lowercase() == low))
                    }
                    (Value::List(xs), target) => {
                        Value::Bool(xs.iter().any(|x| values_equal(x, target)))
                    }
                    _ => Value::Bool(false),
                },
                "startswith" => match (&a, &b) {
                    (Value::Str(hay), Value::Str(prefix)) => {
                        Value::Bool(hay.to_lowercase().starts_with(&prefix.to_lowercase()))
                    }
                    (Value::Strings(xs), Value::Str(prefix)) => Value::Bool(
                        xs.first()
                            .is_some_and(|x| x.to_lowercase() == prefix.to_lowercase()),
                    ),
                    (Value::List(xs), target) => {
                        Value::Bool(xs.first().is_some_and(|x| values_equal(x, target)))
                    }
                    _ => Value::Bool(false),
                },
                "endswith" => match (&a, &b) {
                    (Value::Str(hay), Value::Str(suffix)) => {
                        Value::Bool(hay.to_lowercase().ends_with(&suffix.to_lowercase()))
                    }
                    (Value::Strings(xs), Value::Str(suffix)) => Value::Bool(
                        xs.last()
                            .is_some_and(|x| x.to_lowercase() == suffix.to_lowercase()),
                    ),
                    (Value::List(xs), target) => {
                        Value::Bool(xs.last().is_some_and(|x| values_equal(x, target)))
                    }
                    _ => Value::Bool(false),
                },
                "match" => {
                    let Value::Str(subject) = a else {
                        return Value::Bool(false);
                    };
                    let bounded = slice_max_chars(&subject, MAX_SOURCE_LEN);
                    match b {
                        Value::Regex(re) => Value::Bool(re.is_match(bounded)),
                        Value::List(items) if items.len() == 2 => {
                            if let (Value::Regex(re), Value::Int(group)) = (&items[0], &items[1]) {
                                let captured = usize::try_from(*group)
                                    .ok()
                                    .and_then(|g| re.captures(bounded)?.get(g))
                                    .map(|m| m.as_str().to_string())
                                    .unwrap_or_default();
                                Value::Str(captured)
                            } else {
                                Value::Bool(false)
                            }
                        }
                        _ => Value::Bool(false),
                    }
                }
                "+" => match (a, b) {
                    (Value::Str(mut s), other) => {
                        s.push_str(&value_to_string(&other));
                        Value::Str(slice_max_chars(&s, MAX_SOURCE_LEN).to_string())
                    }
                    (Value::Int(x), Value::Int(y)) => Value::Int(x.saturating_add(y)),
                    _ => Value::Null,
                },
                "-" => match (a, b) {
                    (Value::Int(x), Value::Int(y)) => Value::Int(x.saturating_sub(y)),
                    _ => Value::Null,
                },
                "*" => match (a, b) {
                    (Value::Int(x), Value::Int(y)) => Value::Int(x.saturating_mul(y)),
                    _ => Value::Null,
                },
                "/" => match (a, b) {
                    (Value::Int(x), Value::Int(y)) if y != 0 => Value::Int(x.saturating_div(y)),
                    _ => Value::Null,
                },
                "%" => match (a, b) {
                    (Value::Int(x), Value::Int(y)) if y != 0 => Value::Int(x.wrapping_rem(y)),
                    _ => Value::Null,
                },
                _ => Value::Null,
            }
        }
    }
}
