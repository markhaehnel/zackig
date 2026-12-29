mod feed;
use crate::{Panel, StoreError, store::checked_copy};
pub use feed::{FeedError, Frankfurter, Https, RateSource, Transport, fetch_once};
use gpui_kit::Context;
use jiff::{Timestamp, tz::TimeZone};
use redb::{Database, ReadableDatabase, TableDefinition};
use std::time::Duration;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use zackig_calc::RateTable;

const SNAPSHOT: TableDefinition<u8, (i64, &str, &[u8])> = TableDefinition::new("rates_v1");

#[derive(Clone)]
pub struct RateCache(PathBuf);

impl RateCache {
    pub fn new(root: &Path) -> Self {
        Self(root.join("rates.redb"))
    }

    /// Keep the successful refresh time separate from dates of observation.
    /// A damaged or missing cache is equivalent to a cold start.
    pub fn load(&self) -> Option<(Arc<RateTable>, i64)> {
        std::panic::catch_unwind(|| {
            let db = checked_copy(&self.0).ok()?;
            let tx = db.begin_read().ok()?;
            let table = tx.open_table(SNAPSHOT).ok()?;
            let data = table.get(0).ok()??;
            let (saved, base, bytes) = data.value();
            if bytes.len() > 64 * 1024 {
                return None;
            }
            let rows: Vec<(&str, &str, &str)> = serde_json::from_slice(bytes).ok()?;
            Some((Arc::new(RateTable::new(base, &rows).ok()?), saved))
        })
        .ok()
        .flatten()
    }

    async fn save_with_retry(
        &self,
        table: &RateTable,
        saved: i64,
        delay: impl AsyncFnOnce(),
    ) -> Result<(), StoreError> {
        if self.save(table, saved).is_err() {
            delay().await;
            self.save(table, saved)?;
        }
        Ok(())
    }

    /// Replace the complete file so a later valid refresh also repairs a
    /// corrupt database without ever opening the old file for writing.
    pub fn save(&self, rates: &RateTable, saved: i64) -> Result<(), StoreError> {
        let root = self.0.parent().ok_or(StoreError)?;
        fs::create_dir_all(root).map_err(|_| StoreError)?;
        let tmp = tempfile::NamedTempFile::new_in(root)
            .map_err(|_| StoreError)?
            .into_temp_path();
        let rows: Vec<_> = rates
            .rows()
            .map(|(code, rate, date)| (code.as_str(), rate, date.to_string()))
            .collect();
        let bytes = serde_json::to_vec(&rows).map_err(|_| StoreError)?;
        {
            let db = Database::create(&tmp).map_err(|_| StoreError)?;
            let tx = db.begin_write().map_err(|_| StoreError)?;
            tx.open_table(SNAPSHOT)
                .map_err(|_| StoreError)?
                .insert(0, (saved, rates.base().as_str(), bytes.as_slice()))
                .map_err(|_| StoreError)?;
            tx.commit().map_err(|_| StoreError)?;
        }
        tmp.persist(&self.0).map_err(|_| StoreError)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RefreshAction {
    Idle,
    Fetch(u64),
    Cancel,
}

#[derive(Default)]
pub struct Refresh {
    sequence: u64,
    pending: bool,
    due: Option<i64>,
    failures: u32,
}

fn valid(table: &RateTable, now: Timestamp) -> bool {
    let today = now.to_zoned(TimeZone::UTC).date();
    table.base().as_str() == "EUR" && table.rows().all(|(_, _, date)| date <= today)
}

impl Refresh {
    pub fn restore(
        &mut self,
        now: Timestamp,
        (table, saved): (Arc<RateTable>, i64),
    ) -> Option<Arc<RateTable>> {
        if saved > now.as_second() || !valid(&table, now) {
            return None;
        }
        self.due = Some(saved + 86400);
        Some(table)
    }

    pub fn tick(&mut self, now: Timestamp, enabled: bool) -> RefreshAction {
        if !enabled {
            self.due = None;
            self.failures = 0;
            return if std::mem::take(&mut self.pending) {
                RefreshAction::Cancel
            } else {
                RefreshAction::Idle
            };
        }
        if self.pending || self.due.is_some_and(|due| now.as_second() < due) {
            return RefreshAction::Idle;
        }
        self.sequence += 1;
        self.pending = true;
        RefreshAction::Fetch(self.sequence)
    }

    pub fn complete(
        &mut self,
        id: u64,
        now: Timestamp,
        result: Result<RateTable, FeedError>,
    ) -> Option<Arc<RateTable>> {
        if id != self.sequence || !self.pending {
            return None;
        }
        self.pending = false;
        if let Ok(table) = result
            && valid(&table, now)
        {
            self.failures = 0;
            self.due = Some(now.as_second() + 86400);
            return Some(Arc::new(table));
        }
        self.due = Some(now.as_second() + (900_i64 << self.failures).min(86400));
        self.failures = (self.failures + 1).min(7);
        None
    }
}

#[derive(Default)]
pub(crate) struct Rates {
    pub enabled: bool,
    pub resident: bool,
    pub table: Option<Arc<RateTable>>,
    refresh: Refresh,
    task: Option<gpui_kit::Task<()>>,
    generation: u64,
}

impl Rates {
    fn loaded(
        &mut self,
        generation: u64,
        now: Timestamp,
        loaded: Option<(Arc<RateTable>, i64)>,
    ) -> bool {
        if self.generation != generation || !self.enabled {
            return false;
        }
        self.table = loaded.and_then(|data| self.refresh.restore(now, data));
        true
    }
}

impl Panel {
    pub(crate) fn configure_rates(&mut self, enabled: bool, cx: &mut Context<Self>) -> bool {
        if enabled == self.rates.enabled {
            return false;
        }
        self.rates.enabled = enabled;
        self.rates.table = None;
        self.rates.generation += 1;
        if !enabled {
            self.rates.refresh.tick(Timestamp::now(), false);
            self.rates.task = None;
            return true;
        }

        let generation = self.rates.generation;
        let cache = self.index.cache.as_ref().map(|c| c.rates());
        self.rates.task = Some(cx.spawn(async move |panel, cx| {
            // Finish loading before deciding whether a request is due.
            let reader = cache.clone();
            let loaded = cx
                .background_executor()
                .spawn(async move { reader?.load() })
                .await;
            let resident = panel.update(cx, |panel, cx| {
                if !panel.rates.loaded(generation, Timestamp::now(), loaded) {
                    return false;
                }
                if panel.rates.table.is_some() {
                    panel.refresh_catalog(true);
                    cx.notify();
                }
                panel.rates.resident
            });
            if !matches!(resident, Ok(true)) {
                return;
            }
            loop {
                let action = panel.update(cx, |panel, _| {
                    let rates = &mut panel.rates;
                    if generation != rates.generation {
                        return RefreshAction::Cancel;
                    }
                    rates.refresh.tick(Timestamp::now(), rates.enabled)
                });
                match action {
                    Ok(RefreshAction::Fetch(id)) => {
                        let reply = fetch_once(Frankfurter(Https)).await;
                        let now = Timestamp::now();
                        let accepted = panel.update(cx, |panel, cx| {
                            let table = panel.rates.refresh.complete(id, now, reply)?;
                            panel.rates.table = Some(table.clone());
                            panel.refresh_catalog(true);
                            cx.notify();
                            Some(table)
                        });
                        if let (Ok(Some(table)), Some(writer)) = (accepted, cache.clone()) {
                            let executor = cx.background_executor().clone();
                            let saved = cx.background_executor()
                                .spawn(async move {
                                    writer.save_with_retry(&table, now.as_second(), async || {
                                        executor.timer(Duration::from_secs(1)).await;
                                    }).await
                                })
                                .await;
                            if saved.is_err() {
                                eprintln!("Cannot save exchange rates. Updated rates are available in memory only.");
                            }
                        }
                    }
                    Ok(RefreshAction::Idle) => {}
                    _ => return,
                }
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
            }
        }));
        true
    }
}

#[test]
fn late_cache_load_cannot_overwrite_new_generation() {
    let mut rates = Rates {
        enabled: true,
        generation: 3,
        ..Default::default()
    };
    let now = Timestamp::now();
    let data = RateTable::new("EUR", &[("USD", "1", "2020-01-01")]).unwrap();
    assert!(rates.loaded(3, now, Some((Arc::new(data), now.as_second()))));
    assert!(!rates.loaded(1, now, None));
    assert!(rates.table.is_some());
}

#[test]
fn retry_transient_write_without_another_request() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("blocked");
    fs::write(&root, b"temporary obstacle").unwrap();
    let cache = RateCache::new(&root);
    let table = RateTable::new("EUR", &[("USD", "1", "2020-01-01")]).unwrap();
    let now = Timestamp::now();
    let mut refresh = Refresh::default();
    let RefreshAction::Fetch(id) = refresh.tick(now, true) else {
        panic!()
    };
    let accepted = refresh.complete(id, now, Ok(table)).unwrap();
    assert!(
        futures_lite::future::block_on(cache.save_with_retry(
            &accepted,
            now.as_second(),
            async || {}
        ))
        .is_err()
    );
    assert_eq!(accepted.rows().count(), 1);
    assert_eq!(refresh.tick(now, true), RefreshAction::Idle);
    futures_lite::future::block_on(cache.save_with_retry(&accepted, now.as_second(), async || {
        fs::remove_file(&root).unwrap()
    }))
    .unwrap();
    let (cached, saved) = cache.load().unwrap();
    assert_eq!(saved, now.as_second());
    assert!(cached.rows().eq(accepted.rows()));
}
