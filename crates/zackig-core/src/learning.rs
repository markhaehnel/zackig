use crate::{AppAction, AppId, Receipt, normalize_key};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub struct Learning {
    latches: BTreeMap<String, Latch>,
    usage: BTreeMap<AppId, Usage>,
}

#[derive(Clone)]
struct Latch {
    incumbent: AppId,
    confidence: u8,
    challenger: Option<AppId>,
    streak: u8,
}

#[derive(Clone, Default)]
struct Usage {
    count: u64,
    last_used: i64,
}

impl Latch {
    fn new(id: &AppId) -> Self {
        Self {
            incumbent: id.clone(),
            confidence: 1,
            challenger: None,
            streak: 0,
        }
    }

    fn choose(&mut self, id: &AppId) {
        if id == &self.incumbent {
            self.confidence = (self.confidence + 1).min(3);
            self.challenger = None;
            self.streak = 0;
            return;
        }
        if self.challenger.as_ref() != Some(id) {
            self.challenger = Some(id.clone());
            self.streak = 0;
        }
        self.streak += 1;
        if self.streak >= self.confidence.max(2) {
            // Carry the consecutive successful choices into the new preference.
            *self = Self {
                confidence: self.streak,
                ..Self::new(id)
            };
        }
    }
}

// Temporary privacy guard until the calculator can classify input. Replace
// this and app_key together with the parser's classification at integration.
fn quantity_unit(word: &str) -> bool {
    const SYMBOLS: &[&str] = &[
        "g", "kg", "mg", "lb", "oz", "m", "cm", "mm", "km", "in", "ft", "mi", "yd", "h", "min",
        "s", "ms", "l", "ml", "mph", "kph", "b", "kb", "mb", "gb", "tb", "kib", "mib", "gib",
        "tib", "usd", "eur", "gbp",
    ];
    const NAMES: &[&str] = &[
        "sec",
        "second",
        "minute",
        "hr",
        "hour",
        "day",
        "week",
        "month",
        "year",
        "inch",
        "inches",
        "foot",
        "feet",
        "mile",
        "yard",
        "square",
        "cubic",
        "acre",
        "ounce",
        "pound",
        "ton",
        "tonne",
        "gallon",
        "pint",
        "quart",
        "degree",
        "celsius",
        "fahrenheit",
        "kelvin",
        "dollar",
        "euro",
    ];
    const BASES: &[&str] = &[
        "meter", "metre", "liter", "litre", "gram", "second", "bit", "byte",
    ];
    const PREFIXES: &[&str] = &[
        "nano", "micro", "milli", "centi", "deci", "kilo", "mega", "giga", "tera", "kibi", "mebi",
        "gibi", "tebi",
    ];
    let singular = word.strip_suffix('s').unwrap_or(word);
    SYMBOLS.contains(&word)
        || SYMBOLS.contains(&singular)
        || NAMES.contains(&word)
        || NAMES.contains(&singular)
        || BASES.contains(&singular)
        || PREFIXES.iter().any(|prefix| {
            singular
                .strip_prefix(prefix)
                .is_some_and(|base| BASES.contains(&base))
        })
}

// A receipt confirms an app selection, but an app can share a name
// with an expression. Keep calculator-like input out of both tables.
fn app_key(key: &str) -> bool {
    let first = key
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    if matches!(first, "ans" | "today" | "now" | "pi" | "π")
        || !key.contains(char::is_alphabetic)
        || key.contains(['(', ')', '=', ':', '%', '/', '*', '^', '×', '÷'])
    {
        return false;
    }
    if key.starts_with(char::is_numeric) {
        // Allow app prefixes like 1p, 3d viewer and 7-zip. Reject
        // arithmetic, conversions, mixed quantities and unit suffixes.
        let suffix = key.trim_start_matches(char::is_numeric);
        let suffix = suffix.strip_prefix('-').unwrap_or(suffix);
        let unit = suffix.split_whitespace().next().unwrap_or_default();
        return suffix.starts_with(char::is_alphabetic)
            && suffix.chars().all(|c| c.is_alphabetic() || c == ' ')
            && !quantity_unit(unit)
            && !suffix
                .split_whitespace()
                .any(|token| matches!(token, "in" | "to"));
    }
    !key.contains(char::is_numeric) || !key.contains(['+', '-'])
}

impl Learning {
    pub fn associations(&self) -> impl Iterator<Item = (&str, &AppId, u8, Option<&AppId>, u8)> {
        self.latches.iter().map(|(key, latch)| {
            (
                key.as_str(),
                &latch.incumbent,
                latch.confidence,
                latch.challenger.as_ref(),
                latch.streak,
            )
        })
    }

    pub fn statistics(&self) -> impl Iterator<Item = (&AppId, u64, i64)> {
        self.usage
            .iter()
            .map(|(id, usage)| (id, usage.count, usage.last_used))
    }

    pub fn restore(
        statistics: impl IntoIterator<Item = (AppId, u64, i64)>,
        associations: impl IntoIterator<Item = (String, AppId, u8, Option<AppId>, u8)>,
    ) -> Option<Self> {
        let mut learning = Self::default();
        for (id, count, last_used) in statistics {
            if id.0.is_empty() || count == 0 {
                return None;
            }
            learning.usage.insert(id, Usage { count, last_used });
        }
        for (key, incumbent, confidence, challenger, streak) in associations {
            if normalize_key(&key) != key
                || !app_key(&key)
                || !learning.usage.contains_key(&incumbent)
                || !(1..=3).contains(&confidence)
                || challenger.is_some() != (streak > 0)
                || streak >= confidence.max(2)
                || challenger
                    .as_ref()
                    .is_some_and(|id| id == &incumbent || !learning.usage.contains_key(id))
            {
                return None;
            }
            learning.latches.insert(
                key,
                Latch {
                    incumbent,
                    confidence,
                    challenger,
                    streak,
                },
            );
        }
        Some(learning)
    }

    /// Record a confirmed selection from the matching application rows.
    pub fn record(&mut self, query: &str, receipt: &Receipt, now: i64) {
        if receipt.action == AppAction::Reveal || query.len() > 4096 {
            return;
        }
        let key = normalize_key(query);
        if !app_key(&key) {
            return;
        }
        let id = &receipt.id;
        self.latches
            .entry(key)
            .and_modify(|latch| latch.choose(id))
            .or_insert_with(|| Latch::new(id));
        let usage = self.usage.entry(id.clone()).or_default();
        usage.count = usage.count.saturating_add(1);
        usage.last_used = now;
    }

    pub fn favorite(&self, query: &str) -> Option<&AppId> {
        self.favorite_key(&normalize_key(query))
    }

    pub(crate) fn favorite_key(&self, key: &str) -> Option<&AppId> {
        Some(&self.latches.get(key)?.incumbent)
    }

    /// Unix seconds. A clock rollback gives full weight at most.
    pub(crate) fn score(&self, id: &AppId, now: i64) -> f64 {
        const HALF_LIFE: f64 = 14.0 * 86400.0;
        let Some(usage) = self.usage.get(id) else {
            return 0.0;
        };
        let age = now.saturating_sub(usage.last_used).max(0) as f64;
        (1.0 + usage.count as f64).log2() * (-age / HALF_LIFE).exp2()
    }
}

#[cfg(test)]
mod tests {
    use crate::{AppAction, AppId, Learning, Receipt};

    fn open(id: &str) -> Receipt {
        Receipt {
            id: AppId(id.into()),
            action: AppAction::Open,
        }
    }

    #[test]
    fn independent_latches() {
        let now = 123;
        let mut learned = Learning::default();
        let studio = open("studio").id;
        learned.record("v", &open("vim"), now);
        for _ in 0..3 {
            learned.record(" ＶＳ ", &open("studio"), now);
        }
        for _ in 0..100 {
            learned.record("vsc", &open("code"), now);
        }
        learned.record("vs", &open("code"), now);
        let favorite = |query| learned.favorite(query);
        assert_eq!(favorite("VS"), Some(&studio));
        assert_eq!(favorite("v"), Some(&open("vim").id));
        assert_eq!(favorite("vsc"), Some(&open("code").id));
        learned.record("vs", &open("code"), now);
        assert_eq!(learned.favorite("vs"), Some(&studio));
        learned.record("vs", &open("studio"), now);
        learned.record("vs", &open("code"), now);
        learned.record("vs", &open("other"), now);
        for _ in 0..2 {
            learned.record("vs", &open("code"), now);
        }
        assert_eq!(learned.favorite("vs"), Some(&studio));
        learned.record("vs", &open("code"), now);
        assert_eq!(learned.favorite("vs"), Some(&open("code").id));
        learned.record("v", &open("studio"), now);
        assert_eq!(learned.favorite("v"), Some(&open("vim").id));
        learned.record(
            "v",
            &Receipt {
                action: AppAction::New,
                ..open("studio")
            },
            now,
        );
        assert_eq!(learned.favorite("v"), Some(&studio));
    }

    #[test]
    fn reveal_and_calculator_input_leave_no_trace() {
        let mut learned = Learning::default();
        learned.record(
            "v",
            &Receipt {
                action: AppAction::Reveal,
                ..open("vim")
            },
            0,
        );
        for query in [
            "",
            " ",
            "ANS",
            "ans in mm",
            "today",
            "1kg",
            "sqrt(3)",
            "8:00",
            "1 USD to EUR",
            "1＋2",
            "42",
            "pi",
        ] {
            learned.record(query, &open("vim"), 0);
            assert_eq!(learned.favorite(query), None);
        }
        assert_eq!(learned.favorite("v"), None);
        assert_eq!(learned.score(&open("vim").id, 0), 0.0);
    }

    #[test]
    fn usage_decays_and_clamps_future_dates() {
        let mut learned = Learning::default();
        let vim = open("vim");
        learned.record("vi", &vim, 0);
        let fresh = learned.score(&vim.id, 0);
        assert_eq!(learned.score(&vim.id, i64::MIN), fresh);
        assert_eq!(learned.score(&vim.id, 14 * 86400), fresh / 2.0);
        assert_eq!(learned.score(&vim.id, i64::MAX), 0.0);
        learned.record("vim", &vim, 0);
        assert!(learned.score(&vim.id, 0) > fresh);
        assert!(learned.score(&vim.id, 0) < 2.0 * fresh);
    }
}
