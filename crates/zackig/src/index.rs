use crate::Panel;
use gpui_kit::{Context, RenderImage, Task};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use zackig_core::{ActionError, AppEntry, AppId, Catalog, Receipt, Search};
use zackig_platform::{Discovery, IconBytes};

/// Only display metadata is cached. A preview has an empty native registry.
#[derive(Clone)]
pub struct AppCache(PathBuf);

impl AppCache {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    pub(crate) fn rates(&self) -> crate::RateCache {
        crate::RateCache::new(&self.0)
    }

    // An additional discovery root may contain the cache directory.
    // Avoid a watcher loop and unnecessary writes on periodic rescans.
    fn save_changed(path: PathBuf, bytes: Vec<u8>) {
        if path.metadata().is_ok_and(|m| m.len() == bytes.len() as u64)
            && fs::read(&path).is_ok_and(|current| current == bytes)
        {
            return;
        }
        let _ = fs::write(path, bytes);
    }

    pub fn preview(&self, roots: &[PathBuf]) -> Option<(Arc<Discovery>, Catalog)> {
        let path = self.0.join("apps-v1.json");
        if path.metadata().ok()?.len() > 16 * 1024 * 1024 {
            return None;
        }
        type Saved = (Vec<PathBuf>, Vec<(String, String, bool)>);
        let (paths, entries): Saved = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        if paths != roots {
            return None;
        }
        let catalog = Catalog::new(entries.into_iter().map(|(id, name, can_reveal)| AppEntry {
            id: AppId(id),
            name,
            can_reveal,
        }));
        Some((Arc::new(Discovery::default()), catalog))
    }

    pub fn save(&self, roots: &[PathBuf], catalog: &Catalog) {
        let entries: Vec<_> = catalog
            .entries()
            .map(|e| (&e.id.0, &e.name, e.can_reveal))
            .collect();
        if let Ok(bytes) = serde_json::to_vec(&(roots, entries)) {
            let _ = fs::create_dir_all(&self.0);
            Self::save_changed(self.0.join("apps-v1.json"), bytes);
        }
    }

    fn icon_path(&self, id: &AppId) -> PathBuf {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        id.hash(&mut hash);
        self.0.join(format!("icon-v1-{:016x}.json", hash.finish()))
    }

    fn icon(&self, id: &AppId) -> Option<IconBytes> {
        let path = self.icon_path(id);
        if path.metadata().ok()?.len() > 2 * 1024 * 1024 {
            return None;
        }
        let (saved, width, height, pixels): (String, u32, u32, Vec<u8>) =
            serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        (saved == id.0
            && (1..=256).contains(&width)
            && (1..=256).contains(&height)
            && pixels.len() == (4 * width * height) as usize)
            .then_some(IconBytes {
                width,
                height,
                pixels,
            })
    }

    fn save_icon(&self, id: &AppId, icon: &IconBytes) {
        if let Ok(bytes) = serde_json::to_vec(&(&id.0, icon.width, icon.height, &icon.pixels)) {
            Self::save_changed(self.icon_path(id), bytes);
        }
    }
}

#[derive(Default)]
pub struct Index {
    pub search: Search,
    store: Option<crate::Store>,
    pub(crate) cache: Option<AppCache>,
    preview: bool,
    pub(crate) unavailable_roots: usize,
    generation: u64,
    icons: HashMap<AppId, Option<Arc<RenderImage>>>,
}

impl Index {
    /// Called on a background worker before the first catalog is published.
    pub fn open(root: &Path) -> Self {
        let mut index = Self::default();
        match crate::Store::open(root).and_then(|store| Ok((store.load()?, store))) {
            Ok((learning, store)) => {
                index.search.restore_learning(Some(learning));
                index.store = Some(store);
            }
            Err(_) => {
                eprintln!("Cannot load app preferences. Learning disabled.");
                index.search.restore_learning(None);
            }
        }
        index
    }

    /// Revalidate even when a launch beats classification or matches math.
    /// Only confirmed app queries may update either learning table.
    pub fn finish_launch(
        &mut self,
        app_query: Option<&str>,
        result: Result<Receipt, ActionError>,
        now: i64,
    ) -> Result<(), ActionError> {
        if let Some(query) = app_query {
            return self.record(query, result, now);
        }
        self.search
            .get(&result?.id)
            .map(|_| ())
            .ok_or(ActionError::Unavailable)
    }

    pub fn record(
        &mut self,
        query: &str,
        result: Result<Receipt, ActionError>,
        now: i64,
    ) -> Result<(), ActionError> {
        if self.store.as_ref().is_some_and(crate::Store::failed) {
            self.search.restore_learning(None);
        }
        self.search.record(query, result, now)?;
        if let Some(store) = &self.store
            && !store.failed()
        {
            store.queue(self.search.learning());
        }
        Ok(())
    }

    pub fn shutdown(&mut self) {
        if let Some(store) = self.store.take() {
            // GPUI only allows 200 ms for quit futures. Wait for the worker
            // during teardown, keeping flush and database close off the UI.
            let _ = std::thread::spawn(move || {
                if store.flush().is_err() {
                    eprintln!("Unable to flush app preferences.");
                }
            })
            .join();
        }
    }

    pub fn publish(&mut self, generation: u64, catalog: Catalog) -> bool {
        if generation <= self.generation {
            return false;
        }
        self.generation = generation;
        self.search.replace_catalog(catalog);
        self.icons.clear();
        true
    }

    fn publish_active(
        &mut self,
        cancelled: &AtomicBool,
        generation: u64,
        catalog: Catalog,
    ) -> bool {
        !cancelled.load(Ordering::Acquire) && self.publish(generation, catalog)
    }

    pub(crate) fn icon(&self, id: &AppId) -> Option<Arc<RenderImage>> {
        self.icons.get(id)?.clone()
    }
}

pub(crate) struct Monitor {
    paths: Vec<PathBuf>,
    _worker: Task<()>,
    _stop: mpsc::SyncSender<()>,
    cancelled: Arc<AtomicBool>,
}

// Wait for 250 ms of quiet, capped at eight events or two seconds.
// Further writes are coalesced by the one-slot channel during each scan.
fn debounce(cancelled: &AtomicBool, mut receive: impl FnMut(Duration) -> bool) {
    for _ in 0..8 {
        if cancelled.load(Ordering::Acquire) || !receive(Duration::from_millis(250)) {
            break;
        }
    }
}

impl Panel {
    pub(crate) fn monitor(&mut self, paths: &[String], cx: &mut Context<Self>) {
        let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
        if self.monitor.as_ref().is_some_and(|m| m.paths == paths) {
            return;
        }
        let (stop, changes) = mpsc::sync_channel(1);
        let (tx, rx) = async_channel::bounded(1);
        let mut generation = self.index.generation;
        let roots = paths.clone();
        let cache = self.index.cache.clone();
        // Revoke the old root set before scheduling its replacement.
        if self.monitor.is_some() {
            self.cancel_action(false);
            self.index.unavailable_roots = 0;
            self.index.search.replace_catalog(Catalog::default());
            self.refresh_catalog(false);
        }
        let wake = stop.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let done = cancelled.clone();
        let retired = cancelled.clone();
        std::thread::spawn(move || {
            if generation == 0
                && let Some((desktop, catalog)) = cache.as_ref().and_then(|c| c.preview(&roots))
            {
                generation += 1;
                if tx
                    .send_blocking((generation, desktop, catalog, true, 0))
                    .is_err()
                {
                    return;
                }
            }
            let mut watcher = notify::RecommendedWatcher::new(
                move |event: notify::Result<notify::Event>| {
                    if event.is_ok_and(|e| !e.kind.is_access()) {
                        let _ = wake.try_send(());
                    }
                },
                notify::Config::default().with_follow_symlinks(false),
            )
            .ok();
            if let Some(w) = &mut watcher {
                for root in Discovery::standard_roots().iter().chain(&roots) {
                    if Discovery::valid_root(root) {
                        let _ = w.watch(root, RecursiveMode::Recursive);
                    }
                }
            }
            let mut portable = zackig_platform::PortableRoots::new(&roots);
            loop {
                if done.load(Ordering::Acquire) {
                    break;
                }
                generation += 1;
                let desktop = Arc::new(Discovery::default());
                if let Ok(catalog) = desktop.refresh(&mut portable, true)
                    && !done.load(Ordering::Acquire)
                {
                    if let Some(cache) = &cache {
                        cache.save(&roots, &catalog);
                    }
                    if tx
                        .send_blocking((
                            generation,
                            desktop,
                            catalog,
                            false,
                            portable.unavailable(),
                        ))
                        .is_err()
                    {
                        break;
                    }
                }
                // Filesystem events cover installed/portable roots. Periodically
                // reconcile registry-only changes and unavailable watchers.
                if changes.recv_timeout(Duration::from_secs(300)).is_ok() {
                    debounce(&done, |delay| changes.recv_timeout(delay).is_ok());
                }
            }
        });
        let worker = cx.spawn(async move |panel, cx| {
            while let Ok((generation, desktop, catalog, preview, unavailable)) = rx.recv().await {
                if panel
                    .update(cx, |panel, cx| {
                        if panel.index.publish_active(&retired, generation, catalog) {
                            panel.index.preview = preview;
                            panel.index.unavailable_roots = unavailable;
                            if let Some(life) = &mut panel.lifecycle {
                                life.desktop.discovery = desktop;
                            }
                            panel.refresh_catalog(false);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self.monitor = Some(Monitor {
            paths,
            _worker: worker,
            _stop: stop,
            cancelled,
        });
    }

    pub(crate) fn load_icons(&mut self, first: usize, cx: &mut Context<Self>) {
        let Some(life) = &self.lifecycle else { return };
        let generation = self.index.generation;
        for row in self.router.rows().iter().skip(first).take(9) {
            let Some(app) = row.app() else { continue };
            let id = app.id.clone();
            if self.index.icons.contains_key(&id) {
                continue;
            }
            self.index.icons.insert(id.clone(), None);
            let desktop = life.desktop.discovery.clone();
            let preview = self.index.preview;
            let cache = self.index.cache.clone();
            cx.spawn(async move |panel, cx| {
                let key = id.clone();
                let Some(bytes) = cx
                    .background_executor()
                    .spawn(async move {
                        if preview {
                            return cache?.icon(&key);
                        }
                        let bytes = desktop.icon(&key)?;
                        if let Some(cache) = cache {
                            cache.save_icon(&key, &bytes);
                        }
                        Some(bytes)
                    })
                    .await
                else {
                    return;
                };
                let Some(buffer) =
                    image::RgbaImage::from_raw(bytes.width, bytes.height, bytes.pixels)
                else {
                    return;
                };
                let icon = Arc::new(RenderImage::new([image::Frame::new(buffer)]));
                let _ = panel.update(cx, |panel, cx| {
                    if panel.index.generation == generation {
                        panel.index.icons.insert(id, Some(icon));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self._stop.try_send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_icon_is_a_cache_miss() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AppCache::new(temp.path().to_owned());
        let id = AppId("test".into());
        let icon = IconBytes {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 255],
        };
        cache.save_icon(&id, &icon);
        assert_eq!(cache.icon(&id).unwrap().pixels, icon.pixels);
        fs::write(cache.icon_path(&id), br#"["test",256,256,[]]"#).unwrap();
        assert!(cache.icon(&id).is_none());
        cache.save_icon(&id, &icon);
        assert_eq!(cache.icon(&id).unwrap().pixels, icon.pixels);
    }

    #[test]
    fn sustained_changes_allow_progress() {
        let active = AtomicBool::new(false);
        let mut index = Index::default();
        let mut calls = 0;
        // An event arrives on every receive, even during the scan.
        debounce(&active, |_| {
            calls += 1;
            assert!(calls <= 8);
            true
        });
        assert!(calls > 0);
        assert!(index.publish_active(&active, 1, Catalog::default()));
        assert!(index.publish_active(&active, 2, Catalog::default()));
    }

    #[test]
    fn replaced_configuration_rejects_late_answers() {
        let old = AtomicBool::new(false);
        let current = AtomicBool::new(false);
        let mut index = Index::default();
        old.store(true, Ordering::Release);
        assert!(index.publish_active(&current, 2, Catalog::default()));
        assert!(!index.publish_active(&old, 3, Catalog::default()));
        assert_eq!(index.generation, 2);
    }
}
