use crate::{
    ActionError, AppEntry, AppId, Catalog, Config, Learning, Receipt, catalog::Indexed,
    normalize_key,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Default)]
pub struct Search {
    catalog: Catalog,
    learning: Arc<Learning>,
    learning_disabled: bool,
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

    pub fn learning(&self) -> Arc<Learning> {
        self.learning.clone()
    }

    /// Keep launching even when durable storage is unavailable.
    pub fn restore_learning(&mut self, snapshot: Option<Learning>) {
        self.learning_disabled = snapshot.is_none();
        self.learning = Arc::new(snapshot.unwrap_or_default());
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

    /// Recheck eligibility when the dispatch worker returns.
    pub fn record(
        &mut self,
        query: &str,
        result: Result<Receipt, ActionError>,
        now: i64,
    ) -> Result<(), ActionError> {
        let receipt = result?;
        let app = self
            .catalog
            .0
            .get(&receipt.id)
            .filter(|app| self.eligible(app))
            .ok_or(ActionError::Unavailable)?;
        if !self.learning_disabled && query.len() <= 4096 {
            let key = normalize_key(query);
            let matched = ordinary(app, &key).is_some()
                || self
                    .aliases
                    .get(&key)
                    .is_some_and(|target| target == &app.key || target == &app.id_key);
            if matched
                || (key.chars().count() >= 4
                    && one_edit(&key.chars().collect::<Vec<_>>(), &app.chars))
            {
                Arc::make_mut(&mut self.learning).record(query, &receipt, now);
            }
        }
        Ok(())
    }

    pub fn rank(&self, query: &str, now: i64) -> Vec<AppId> {
        self.rank_with_aliases(query, now).0
    }

    pub(crate) fn rank_with_aliases(&self, query: &str, now: i64) -> (Vec<AppId>, usize) {
        // Bound normalization and fuzzy matching even on large pastes.
        if query.len() > 4096 {
            return (vec![], 0);
        }
        let query = normalize_key(query);
        if query.is_empty() {
            return (vec![], 0);
        }
        let alias = self.aliases.get(&query);
        let favorite = self.learning.favorite_key(&query);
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
        // Keep aliases and exact-query preferences in separate tiers.
        // Two doublings of recent usage can bridge one ordinary quality step.
        matches.sort_by_cached_key(|&(quality, name, id)| {
            let (tier, score) = match quality {
                Quality::Alias => (0, 0.0),
                _ if favorite == Some(id) => (1, 0.0),
                _ => (2, 2.0 * quality as u8 as f64 - self.learning.score(id, now)),
            };
            (tier, (score * 1_000_000.0).round() as i64, name, id)
        });
        let aliases = matches
            .iter()
            .take_while(|(q, _, _)| matches!(q, Quality::Alias))
            .count();
        (
            matches.into_iter().map(|(_, _, id)| id.clone()).collect(),
            aliases,
        )
    }
}

#[derive(Clone, Copy)]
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

    #[test]
    fn independent_latches_override_frecency_below_aliases_and_exclusions() {
        use crate::{ActionError, AppAction, AppRequest, Receipt};
        let mut config = Config::default();
        let mut apps = search(
            &[
                ("a", "Vim"),
                ("b", "Visual Studio"),
                ("c", "Visual Studio Code"),
            ],
            &config,
        );
        let open = |key| Receipt {
            id: id(key),
            action: AppAction::Open,
        };
        let failed = AppRequest::new(&apps, &id("b"), AppAction::Open)
            .unwrap()
            .dispatch(|_, _| Err(ActionError::Failed));
        assert_eq!(apps.record("v", failed, 0), Err(ActionError::Failed));
        assert_eq!(apps.rank("v", 0)[0], id("a"));
        apps.record("v", Ok(open("b")), 0).unwrap();
        assert_eq!(apps.rank("V", 0)[0], id("b"));
        for _ in 0..3 {
            apps.record("vsc", Ok(open("c")), 0).unwrap();
        }
        assert_eq!(apps.rank("v", 0), [id("b"), id("c"), id("a")]);
        assert_eq!(apps.rank("vi", 0)[0], id("c"));
        apps.record("vim", Ok(open("a")), 28 * 86400).unwrap();
        assert_eq!(apps.rank("vi", 28 * 86400)[0], id("a"));
        config.aliases.insert("v".into(), "Vim".into());
        apps.configure(&config);
        assert_eq!(apps.rank("v", 0), [id("a"), id("b"), id("c")]);
        config.exclude.push("b".into());
        config.aliases.clear();
        apps.configure(&config);
        assert_eq!(apps.rank("v", 0), [id("c"), id("a")]);
        assert_eq!(
            apps.record("v", Ok(open("b")), 0),
            Err(ActionError::Unavailable)
        );
        apps.replace_catalog(Catalog::default());
        apps.configure(&Config::default());
        assert!(apps.rank("v", 0).is_empty());
    }

    #[test]
    fn favorite_keeps_other_typo_choices_available() {
        use crate::{AppAction, Receipt};
        let mut apps = search(&[("a", "Safara"), ("b", "Safari")], &Config::default());
        apps.record(
            "safaro",
            Ok(Receipt {
                id: id("b"),
                action: AppAction::Open,
            }),
            0,
        )
        .unwrap();
        assert_eq!(apps.rank("safaro", 0), [id("b"), id("a")]);
    }

    #[test]
    fn ambiguous_app_shortcuts_promote_and_update_usage() {
        use crate::{AppAction, Receipt};
        for (query, first, chosen) in [
            ("1p", "1Panel", "1Password"),
            ("3d", "3D Builder", "3D Viewer"),
            ("7-z", "7-Zebra", "7-Zip"),
            ("3d v", "3D Vector", "3D Viewer"),
            ("vs-", "VS-Alpha", "VS-Code"),
            ("net.", "Net.A", "Net.B"),
            ("c++", "C++ Builder", "C++ Tools"),
        ] {
            let mut apps = search(&[("a", first), ("b", chosen)], &Config::default());
            assert_eq!(apps.rank(query, 0), [id("a"), id("b")]);
            apps.record(
                "9x",
                Ok(Receipt {
                    id: id("b"),
                    action: AppAction::Open,
                }),
                0,
            )
            .unwrap();
            assert_eq!(apps.learning.favorite("9x"), None);
            apps.record(
                query,
                Ok(Receipt {
                    id: id("b"),
                    action: AppAction::Open,
                }),
                0,
            )
            .unwrap();
            assert_eq!(apps.learning.favorite(query), Some(&id("b")), "{query}");
            assert_eq!(apps.rank(query, 0), [id("b"), id("a")]);
            assert_eq!(apps.learning.score(&id("b"), 0), 1.0);
        }
    }

    #[test]
    fn calculator_input_is_private_even_with_an_app_match() {
        use crate::{AppAction, Receipt};
        for query in [
            "1kg",
            "2hours",
            "1inch",
            "3inches",
            "6feet",
            "15minutes",
            "9kilometres",
            "4liters",
            "2megabytes",
            "13GiB",
            "12pounds",
            "1day",
            "3square meters",
            "3+2",
            "1 USD to EUR",
            "8:00",
            "ans/2",
            "sqrt(3)",
            "42",
            "1.5m",
            "2h 30min",
        ] {
            let mut apps = search(&[("a", query)], &Config::default());
            assert_eq!(apps.rank(query, 0), [id("a")]);
            apps.record(
                query,
                Ok(Receipt {
                    id: id("a"),
                    action: AppAction::Open,
                }),
                0,
            )
            .unwrap();
            assert_eq!(apps.learning.favorite(query), None, "{query}");
            assert_eq!(apps.learning.score(&id("a"), 0), 0.0);
        }
    }
}
