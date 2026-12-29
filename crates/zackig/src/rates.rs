use crate::{Panel, StoreError, store::checked_copy};
use gpui_kit::Context;
use redb::{Database, ReadableDatabase, TableDefinition};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use zackig_calc::RateTable;

const SNAPSHOT: TableDefinition<u8, (i64, &str, &[u8])> = TableDefinition::new("rates_v1");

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

#[derive(Default)]
pub(crate) struct Rates {
    pub enabled: bool,
    pub table: Option<Arc<RateTable>>,
    generation: u64,
}

impl Panel {
    pub(crate) fn configure_rates(&mut self, enabled: bool, cx: &mut Context<Self>) -> bool {
        if enabled == self.rates.enabled {
            return false;
        }
        self.rates.enabled = enabled;
        self.rates.table = None;
        self.rates.generation += 1;
        let generation = self.rates.generation;
        if enabled && let Some(cache) = self.index.cache.as_ref().map(|c| c.rates()) {
            cx.spawn(async move |panel, cx| {
                let loaded = cx
                    .background_executor()
                    .spawn(async move { cache.load() })
                    .await;
                if let Some((rates, _)) = loaded {
                    let _ = panel.update(cx, |panel, cx| {
                        if generation == panel.rates.generation {
                            panel.rates.table = Some(rates);
                            panel.refresh_catalog(true);
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
        true
    }
}
