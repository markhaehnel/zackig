use crate::Panel;
use gpui_kit::{Context, RenderImage, Task};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use zackig_core::{AppId, Catalog, Search};
use zackig_platform::Discovery;

#[derive(Default)]
pub struct Index {
    pub search: Search,
    generation: u64,
    icons: HashMap<AppId, Option<Arc<RenderImage>>>,
}

impl Index {
    pub fn publish(&mut self, generation: u64, catalog: Catalog) -> bool {
        if generation <= self.generation {
            return false;
        }
        self.generation = generation;
        self.search.replace_catalog(catalog);
        self.icons.clear();
        true
    }

    pub(crate) fn icon(&self, id: &AppId) -> Option<Arc<RenderImage>> {
        self.icons.get(id)?.clone()
    }
}

pub(crate) struct Monitor {
    paths: Vec<PathBuf>,
    _worker: Task<()>,
    _stop: mpsc::SyncSender<()>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
}

impl Panel {
    pub(crate) fn monitor(&mut self, paths: &[String], cx: &mut Context<Self>) {
        let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
        if self.monitor.as_ref().is_some_and(|m| m.paths == paths) {
            return;
        }
        let (stop, changes) = mpsc::sync_channel(1);
        let (tx, rx) = async_channel::bounded(1);
        let version = Arc::new(AtomicU64::new(self.index.generation + 1));
        let current = version.clone();
        let roots = paths.clone();
        let wake = stop.clone();
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done = cancelled.clone();
        std::thread::spawn(move || {
            let events = version.clone();
            let mut watcher = notify::RecommendedWatcher::new(
                move |event: notify::Result<notify::Event>| {
                    if event.is_ok_and(|e| !e.kind.is_access()) {
                        events.fetch_add(1, Ordering::Relaxed);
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
            loop {
                if done.load(Ordering::Acquire) {
                    break;
                }
                let generation = version.load(Ordering::Relaxed);
                let desktop = Arc::new(Discovery::default());
                if let Ok(catalog) = desktop.scan(&roots)
                    && tx.force_send((generation, desktop, catalog)).is_err()
                {
                    break;
                }
                // Filesystem events cover installed/portable roots. Periodically
                // reconcile registry-only changes and unavailable watchers.
                if changes.recv_timeout(Duration::from_secs(300)).is_ok() {
                    while !done.load(Ordering::Acquire)
                        && changes.recv_timeout(Duration::from_millis(250)).is_ok()
                    {
                    }
                }
                version.fetch_add(1, Ordering::Relaxed);
            }
        });
        let worker = cx.spawn(async move |panel, cx| {
            while let Ok((generation, desktop, catalog)) = rx.recv().await {
                if panel
                    .update(cx, |panel, cx| {
                        if generation == current.load(Ordering::Relaxed)
                            && panel.index.publish(generation, catalog)
                        {
                            if let Some(life) = &mut panel.lifecycle {
                                life.desktop.discovery = desktop;
                            }
                            panel.refresh_catalog();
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
        for row in self.rows.iter().skip(first).take(9) {
            let id = row.0.id.clone();
            if self.index.icons.contains_key(&id) {
                continue;
            }
            self.index.icons.insert(id.clone(), None);
            let desktop = life.desktop.discovery.clone();
            cx.spawn(async move |panel, cx| {
                let key = id.clone();
                let Some(bytes) = cx
                    .background_executor()
                    .spawn(async move { desktop.icon(&key) })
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
