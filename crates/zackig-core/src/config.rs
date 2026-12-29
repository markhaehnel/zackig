use crate::{Display, History};
use keyboard_types::{Code, Modifiers};
use std::collections::{BTreeMap, HashSet};
use toml_edit::{Document, Item, TableLike};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Host {
    MacOS,
    Windows,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Code,
}

impl Shortcut {
    fn parse(value: &str) -> Option<Self> {
        let (prefix, key) = value.rsplit_once('+')?;
        let mut modifiers = Modifiers::empty();
        for token in prefix.split('+') {
            let modifier = match token.trim().to_ascii_lowercase().as_str() {
                "alt" | "option" => Modifiers::ALT,
                "ctrl" | "control" => Modifiers::CONTROL,
                "shift" => Modifiers::SHIFT,
                "cmd" | "command" | "win" => Modifiers::META,
                _ => return None,
            };
            if modifiers.contains(modifier) {
                return None;
            }
            modifiers.insert(modifier);
        }
        let key = match key.trim().to_ascii_uppercase().as_str() {
            "SPACE" => Code::Space,
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic() => {
                format!("Key{s}").parse().ok()?
            }
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_digit() => {
                format!("Digit{s}").parse().ok()?
            }
            s if s
                .strip_prefix('F')
                .is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=12).contains(&n))) =>
            {
                s.parse().ok()?
            }
            _ => return None,
        };
        Some(Self { modifiers, key })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: usize,
    pub column: usize,
    pub message: &'static str,
}

impl Diagnostic {
    pub fn file(message: &'static str) -> Self {
        Self {
            line: 1,
            column: 1,
            message,
        }
    }

    fn at(text: &str, span: Option<std::ops::Range<usize>>, message: &'static str) -> Self {
        let prefix = &text[..text.floor_char_boundary(span.map_or(0, |s| s.start))];
        Self {
            line: 1 + prefix.bytes().filter(|b| *b == b'\n').count(),
            column: 1 + prefix.rsplit('\n').next().unwrap().chars().count(),
            message,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub hotkey: Shortcut,
    pub launch_at_login: bool,
    pub precise_window_control: bool,
    pub theme: Appearance,
    pub display: Display,
    pub restore_timeout_seconds: u32,
    pub history_size: usize,
    pub output_locale: String,
    pub clipboard_locale: String,
    pub precision: u8,
    pub currency_enabled: bool,
    pub additional_paths: Vec<String>,
    pub exclude: Vec<String>,
    pub aliases: BTreeMap<String, String>,
    pub shortcut_error: Diagnostic,
    pub login_error: Diagnostic,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: Shortcut {
                modifiers: Modifiers::ALT,
                key: Code::Space,
            },
            launch_at_login: false,
            precise_window_control: false,
            theme: Appearance::System,
            display: Display::Primary,
            restore_timeout_seconds: 30,
            history_size: History::MAX_SIZE,
            output_locale: "system".into(),
            clipboard_locale: "system".into(),
            precision: 10,
            currency_enabled: false,
            additional_paths: vec![],
            exclude: vec![],
            aliases: BTreeMap::new(),
            shortcut_error: Diagnostic::file("Shortcut unavailable. Choose another hotkey."),
            login_error: Diagnostic::file("Cannot update launch at login."),
        }
    }
}

/// Shared normalization for alias lookup and app search.
pub fn normalize_key(key: &str) -> String {
    key.trim().nfkc().collect::<String>().to_lowercase()
}

impl Config {
    pub fn parse(text: &str, host: Host) -> Result<Self, Diagnostic> {
        let doc = Document::parse(text)
            .map_err(|e| Diagnostic::at(text, e.span(), "Invalid TOML syntax."))?;
        let mut shared = Self::default();
        shared.merge(text, doc.as_table(), None, None)?;
        let aliases = doc.get("aliases").and_then(Item::as_table_like);
        let mut result = shared.clone();
        // Validate both overrides even when only one applies on this host.
        for (name, platform) in [("macos", Host::MacOS), ("windows", Host::Windows)] {
            if let Some(item) = doc.get(name) {
                let table = item
                    .as_table_like()
                    .ok_or_else(|| Diagnostic::at(text, item.span(), "Expected platform table."))?;
                let mut candidate = shared.clone();
                candidate.merge(text, table, Some(platform), aliases)?;
                if platform == host {
                    result = candidate;
                }
            }
        }
        Ok(result)
    }

    fn merge(
        &mut self,
        text: &str,
        root: &dyn TableLike,
        platform: Option<Host>,
        shared_aliases: Option<&dyn TableLike>,
    ) -> Result<(), Diagnostic> {
        for (section, item) in root.iter() {
            let error = |message| Diagnostic::at(text, item.span(), message);
            match (section, platform) {
                ("macos" | "windows", None) => continue,
                ("precise_window_control", Some(Host::MacOS)) => {
                    self.precise_window_control = item
                        .as_bool()
                        .ok_or_else(|| error("Expected true or false."))?;
                    continue;
                }
                (
                    "general" | "appearance" | "window" | "search" | "calculator" | "currency"
                    | "applications" | "aliases",
                    _,
                ) => {}
                _ => return Err(error("Unknown settings section.")),
            }
            let table = item
                .as_table_like()
                .ok_or_else(|| error("Expected a settings table."))?;
            let mut seen = HashSet::new();
            for (name, value) in table.iter() {
                let error = |message| Diagnostic::at(text, value.span(), message);
                let boolean = || {
                    value
                        .as_bool()
                        .ok_or_else(|| error("Expected true or false."))
                };
                let string =
                    || valid_string(value).ok_or_else(|| error("Expected a nonempty string."));
                match (section, name) {
                    ("general", "hotkey") => {
                        self.hotkey = Shortcut::parse(string()?)
                            .ok_or_else(|| error("Invalid shortcut. Try Ctrl+Alt+J."))?;
                        self.shortcut_error = error(self.shortcut_error.message);
                    }
                    ("general", "launch_at_login") => {
                        self.launch_at_login = boolean()?;
                        self.login_error = error(self.login_error.message);
                    }
                    ("appearance", "theme") => {
                        self.theme = match string()? {
                            "system" => Appearance::System,
                            "light" => Appearance::Light,
                            "dark" => Appearance::Dark,
                            _ => return Err(error("Expected system, light or dark.")),
                        }
                    }
                    ("window", "display") => {
                        self.display = match string()? {
                            "primary" => Display::Primary,
                            "focused" => Display::Focused,
                            "cursor" => Display::Cursor,
                            _ => return Err(error("Expected primary, focused or cursor.")),
                        }
                    }
                    ("search", "restore_timeout_seconds") => {
                        self.restore_timeout_seconds = value
                            .as_integer()
                            .and_then(|n| n.try_into().ok())
                            .ok_or_else(|| {
                                error("Expected nonnegative seconds within u32 range.")
                            })?
                    }
                    ("search", "history_size") => {
                        self.history_size = value
                            .as_integer()
                            .and_then(|n| usize::try_from(n).ok())
                            .filter(|n| *n <= History::MAX_SIZE)
                            .ok_or_else(|| error("Expected history size from 0 to 50."))?
                    }
                    ("calculator", "precision") => {
                        self.precision = value
                            .as_integer()
                            .filter(|n| (1..=100).contains(n))
                            .ok_or_else(|| error("Expected precision from 1 to 100."))?
                            as u8
                    }
                    ("calculator", "output_locale" | "clipboard_locale") => {
                        let locale = string()?;
                        if locale != "system" && locale.parse::<icu_locale_core::Locale>().is_err()
                        {
                            return Err(error("Expected system or a language tag like de-DE."));
                        }
                        if name == "output_locale" {
                            self.output_locale = locale.into();
                        } else {
                            self.clipboard_locale = locale.into();
                        }
                    }
                    ("currency", "enabled") => self.currency_enabled = boolean()?,
                    ("applications", "additional_paths" | "exclude") => {
                        let list = value
                            .as_array()
                            .and_then(|a| {
                                a.iter()
                                    .map(|v| v.as_str().filter(|s| is_valid(s)).map(String::from))
                                    .collect::<Option<Vec<_>>>()
                            })
                            .ok_or_else(|| error("Expected an array of nonempty strings."))?;
                        if name == "additional_paths" {
                            self.additional_paths = list;
                        } else {
                            self.exclude = list;
                        }
                    }
                    ("aliases", alias) => {
                        let key = normalize_key(alias);
                        // Allow an exact platform override. A second spelling
                        // of the same normalized name is ambiguous.
                        let conflict = self.aliases.contains_key(&key)
                            && shared_aliases.is_some_and(|table| !table.contains_key(alias));
                        if conflict || !is_valid(&key) || !seen.insert(key.clone()) {
                            return Err(error("Empty or conflicting alias."));
                        }
                        self.aliases.insert(key, string()?.into());
                    }
                    _ => return Err(error("Unknown setting.")),
                }
            }
        }
        Ok(())
    }
}

fn is_valid(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains(char::is_control)
}
fn valid_string(item: &Item) -> Option<&str> {
    item.as_str().filter(|s| is_valid(s))
}
