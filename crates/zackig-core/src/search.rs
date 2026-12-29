use crate::{AppEntry, AppId, Catalog, Config, catalog::Indexed, normalize_key};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Search {
    catalog: Catalog,
    aliases: BTreeMap<String, String>,
    excluded: BTreeSet<String>,
}

impl Search {
    pub fn new(catalog: Catalog, config: &Config) -> Self {
        let mut search = Self {
            catalog,
            ..Self::default()
        };
        search.configure(config);
        search
    }

    pub fn configure(&mut self, config: &Config) {
        self.aliases = config
            .aliases
            .iter()
            .map(|(key, target)| (normalize_key(key), normalize_key(target)))
            .collect();
        self.excluded = config.exclude.iter().map(|s| normalize_key(s)).collect();
    }

    pub fn replace_catalog(&mut self, catalog: Catalog) {
        self.catalog = catalog;
    }

    fn eligible(&self, app: &Indexed) -> bool {
        !self.excluded.contains(&app.key) && !self.excluded.contains(&app.id_key)
    }

    pub fn get(&self, id: &AppId) -> Option<&AppEntry> {
        self.catalog
            .0
            .get(id)
            .filter(|app| self.eligible(app))
            .map(|app| &app.entry)
    }

    pub fn rank(&self, query: &str, _now: i64) -> Vec<AppId> {
        // Bound normalization and fuzzy matching even on large pastes.
        if query.len() > 4096 {
            return vec![];
        }
        let query = normalize_key(query);
        if query.is_empty() {
            return vec![];
        }
        let alias = self.aliases.get(&query);
        let eligible = self.catalog.0.values().filter(|app| self.eligible(app));
        let mut matches: Vec<_> = eligible
            .clone()
            .filter_map(|app| {
                let quality =
                    if alias.is_some_and(|target| target == &app.key || target == &app.id_key) {
                        Quality::Alias
                    } else {
                        ordinary(app, &query)?
                    };
                Some((quality, &app.key, &app.entry.id))
            })
            .collect();

        if matches.is_empty() && query.chars().count() >= 4 {
            let chars: Vec<_> = query.chars().collect();
            for app in eligible.filter(|app| one_edit(&chars, &app.chars)) {
                matches.push((Quality::Typo, &app.key, &app.entry.id));
            }
        }
        matches.sort_unstable();
        matches.into_iter().map(|(_, _, id)| id.clone()).collect()
    }
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum Quality {
    Alias,
    Exact,
    Prefix,
    Word,
    Initials,
    Subsequence,
    Typo,
}

fn ordinary(app: &Indexed, query: &str) -> Option<Quality> {
    if app.key == query {
        Some(Quality::Exact)
    } else if app.key.starts_with(query) {
        Some(Quality::Prefix)
    } else if app.starts.iter().any(|&i| app.key[i..].starts_with(query)) {
        Some(Quality::Word)
    } else if app.initials.starts_with(query) {
        Some(Quality::Initials)
    } else {
        let mut chars = app.chars.iter();
        query
            .chars()
            .all(|q| chars.any(|&ch| ch == q))
            .then_some(Quality::Subsequence)
    }
}

// Compare only the suffix after the first mismatch. No edit distance matrix.
fn one_edit(a: &[char], b: &[char]) -> bool {
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let i = a.iter().zip(b).take_while(|(l, r)| l == r).count();
    match (&a[i..], &b[i..]) {
        ([_, tail @ ..], other) if tail == other => true,
        (other, [_, tail @ ..]) if tail == other => true,
        ([_, left @ ..], [_, right @ ..]) if left == right => true,
        ([x, y, left @ ..], [v, w, right @ ..]) => x == w && y == v && left == right,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::{AppEntry, AppId, Catalog, Config, Search};

    fn id(s: &str) -> AppId {
        AppId(s.into())
    }

    fn search(entries: &[(&str, &str)], config: &Config) -> Search {
        let catalog = Catalog::new(entries.iter().map(|(key, name)| AppEntry {
            id: id(key),
            name: name.to_string(),
            can_reveal: true,
        }));
        Search::new(catalog, config)
    }

    #[test]
    fn match_priority() {
        let mut config = Config::default();
        config.aliases.insert("vi".into(), "Firefox".into());
        config.aliases.insert("hidden".into(), "blocked".into());
        config.exclude.extend(["BLOCKED".into(), "Private".into()]);
        let apps = search(
            &[
                ("studio", "Visual Studio"),
                ("code", "Visual Studio Code"),
                ("firefox", "Firefox"),
                ("safari", "Safari"),
                ("blocked", "Visual"),
                ("other", "Private"),
                ("z", "View"),
                ("a", "View"),
                ("vim", "Vim"),
            ],
            &config,
        );
        let rank = |q| apps.rank(q, 0);
        let code = id("code");
        assert_eq!(rank("vsc")[0], code);
        assert_eq!(rank("frfx"), [id("firefox")]);
        assert_eq!(rank("safrai"), [id("safari")]);
        assert!(rank("vmi").is_empty());
        assert_eq!(
            rank(" Vi "),
            [
                id("firefox"),
                id("a"),
                id("z"),
                id("vim"),
                id("studio"),
                code
            ]
        );
        assert!(rank("hidden").is_empty());
        assert!(rank("private").is_empty());
        assert!(rank("  ").is_empty());
    }

    #[test]
    fn match_priority_orders_unicode_names_by_quality_before_name() {
        let apps = search(
            &[
                ("fuzzy", "A Café"),
                ("initials", "Club-Foo"),
                ("word", "B Cf"),
                ("prefix", "Cf Studio"),
                ("exact", "ＣＦ"),
            ],
            &Config::default(),
        );
        assert_eq!(
            apps.rank("cf", 0),
            [
                id("exact"),
                id("prefix"),
                id("word"),
                id("initials"),
                id("fuzzy")
            ]
        );
        assert_eq!(apps.rank("cafe\u{301}", 0), [id("fuzzy")]);
    }

    #[test]
    fn match_priority_corrects_one_edit_only_as_fallback() {
        let apps = search(
            &[("browser", "Safari"), ("second", "Safrai Helper")],
            &Config::default(),
        );
        assert_eq!(apps.rank("safrai", 0), [id("second")]);
        for q in ["safarii", "saxfari", "safori"] {
            assert_eq!(apps.rank(q, 0), [id("browser")]);
        }
        let short = search(&[("browser", "Safari"), ("vim", "Vim")], &Config::default());
        assert_eq!(short.rank("safri", 0), [id("browser")]);
        assert_eq!(short.rank("vimm", 0), [id("vim")]);
        assert!(short.rank("safxxi", 0).is_empty());
    }
}
