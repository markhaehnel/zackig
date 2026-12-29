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

impl Learning {
    /// Store only app-like keys. Err on the side of skipping ambiguous
    /// selections such as quantities, clock times and calculator keywords.
    pub fn record(&mut self, query: &str, receipt: &Receipt, now: i64) {
        if receipt.action == AppAction::Reveal || query.len() > 4096 {
            return;
        }
        let key = normalize_key(query);
        if !key.starts_with(char::is_alphabetic)
            || !key.chars().all(|c| c.is_alphanumeric() || c == ' ')
            || matches!(
                key.split_whitespace().next(),
                Some("ans" | "today" | "now" | "pi" | "π")
            )
        {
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
