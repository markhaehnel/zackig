use crate::Panel;
use gpui_kit::{Context, RenderImage, Task};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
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
        let wake = stop.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let done = cancelled.clone();
        let retired = cancelled.clone();
        std::thread::spawn(move || {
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
            loop {
                if done.load(Ordering::Acquire) {
                    break;
                }
                generation += 1;
                let desktop = Arc::new(Discovery::default());
                if let Ok(catalog) = desktop.scan(&roots)
                    && tx.send_blocking((generation, desktop, catalog)).is_err()
                {
                    break;
                }
                // Filesystem events cover installed/portable roots. Periodically
                // reconcile registry-only changes and unavailable watchers.
                if changes.recv_timeout(Duration::from_secs(300)).is_ok() {
                    debounce(&done, |delay| changes.recv_timeout(delay).is_ok());
                }
            }
        });
        let worker = cx.spawn(async move |panel, cx| {
            while let Ok((generation, desktop, catalog)) = rx.recv().await {
                if panel
                    .update(cx, |panel, cx| {
                        if panel.index.publish_active(&retired, generation, catalog) {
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
            let id = row.app().id.clone();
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

#[cfg(test)]
mod tests {
    use super::*;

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
