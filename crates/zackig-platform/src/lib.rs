use std::{
    cell::{Cell, RefCell},
    fs::{File, OpenOptions, TryLockError},
    io,
    time::SystemTime,
};
use zackig_core::{Activation, Display, Failure, TargetId, WorkArea};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::{catalog, launch, window};
#[cfg(windows)]
mod windows;
pub use window::NativeDesktop;
#[cfg(windows)]
use windows::{catalog, launch, window};

#[cfg(windows)]
pub use windows::launch::ForegroundTracker;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum DispatchStage {
    Submit,
    FollowUp,
}

#[cfg(target_os = "macos")]
pub use macos::clipboard::system_locale;
#[cfg(windows)]
pub use windows::clipboard::system_locale;

#[derive(Debug)]
pub struct ClipboardError;

pub trait Desktop {
    fn copy(&self, text: &str) -> Result<(), ClipboardError>;
    fn dispatch(&self, id: &AppId, action: AppAction) -> Result<Receipt, ActionError> {
        self.discovery().dispatch(id, action, false, |_| true)
    }
    fn discovery(&self) -> &Discovery;
    fn scan(&self, paths: &[PathBuf]) -> Result<Catalog, ScanError> {
        self.discovery().scan(paths)
    }
    fn icon(&self, id: &AppId) -> Option<IconBytes> {
        self.discovery().icon(id)
    }
    fn work_area(&self, mode: Display, prior: Option<TargetId>) -> WorkArea;
    fn foreground(&self) -> Option<TargetId>;
    fn show(&self, id: Activation) -> Result<(), Failure>;
    fn hide(&self) -> Result<(), Failure>;
    fn restore(&self, target: TargetId) -> Result<(), Failure>;
    fn key(&self) -> bool;
    fn visible(&self) -> bool;
}

// One resident panel needs only the latest target. Never expose or reuse
// process IDs or native pointers as Core identities.
struct Targets<T> {
    generation: Cell<u64>,
    latest: RefCell<Option<T>>,
}

impl<T> Targets<T> {
    fn new() -> Self {
        Self {
            generation: Cell::new(0),
            latest: RefCell::new(None),
        }
    }
    fn capture(&self, target: T) -> TargetId {
        let id = self.generation.get() + 1;
        self.generation.set(id);
        self.latest.replace(Some(target));
        TargetId(id)
    }
    fn lookup(&self, id: TargetId) -> Option<T>
    where
        T: Clone,
    {
        (self.generation.get() == id.0)
            .then(|| self.latest.borrow().clone())
            .flatten()
    }
    fn take(&self, id: TargetId) -> Option<T> {
        (self.generation.get() == id.0)
            .then(|| self.latest.take())
            .flatten()
    }
}

pub struct Instance {
    lock: File,
    last_request: SystemTime,
}

impl Instance {
    /// An OS lock expires with the process. A duplicate launch touches the
    /// lock to request a manual open if the global shortcut is unavailable.
    pub fn acquire(dir: &std::path::Path) -> io::Result<Option<Self>> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("session-{}.lock", window::session_id()?));
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self {
                last_request: lock.metadata()?.modified()?,
                lock,
            })),
            Err(TryLockError::WouldBlock) => {
                lock.set_modified(SystemTime::now())?;
                Ok(None)
            }
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    pub fn manual_open_requested(&mut self) -> io::Result<bool> {
        let changed = self.lock.metadata()?.modified()?;
        Ok(std::mem::replace(&mut self.last_request, changed) != changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_portable_scan_preserves_installed_targets_and_discards_partial_reads() {
        let mut installed = Registrations::default();
        installed.package("native", "Installed");
        let mut roots = PortableRoots::new(&["offline".into()]);
        roots.refresh(&mut installed, |partial, _| {
            partial.executable("Partial.exe".into(), "Partial");
            Err(ScanError)
        });
        assert_eq!(roots.unavailable(), 1);
        assert_eq!(installed.entries.len(), 1);
        assert!(
            matches!(&installed.entries[&AppId("package:native".into())].1,
            Target::Package(id) if id == "native")
        );
    }

    #[test]
    fn obsolete_target_cannot_consume_replacement() {
        let targets = Targets::new();
        let a = targets.capture(1);
        let b = targets.capture(2);
        assert!(targets.lookup(a).is_none());
        assert_eq!(targets.lookup(b), Some(2));
        assert!(targets.take(a).is_none());
        assert_eq!(targets.take(b), Some(2));
        assert!(targets.take(b).is_none());
    }
}

#[cfg(target_os = "macos")]
pub use macos::resident::{ShortcutManager, open_config, owns_login, set_login};
#[cfg(windows)]
pub use windows::resident::{open_config, owns_login, set_login};

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::RwLock,
};
use zackig_core::{ActionError, AppAction, AppEntry, AppId, Catalog, Receipt};

#[derive(Debug)]
pub struct ScanError;

/// Top-down BGRA for GPUI.
pub struct IconBytes {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub enum Target {
    File(PathBuf),
    Package(String),
}

/// Collect validated native registrations in source priority order.
/// Two paths can identify one app, or two sources can identify one path.
#[derive(Default)]
pub struct Registrations {
    entries: BTreeMap<AppId, (AppEntry, Target)>,
    paths: BTreeSet<PathBuf>,
}

impl Registrations {
    fn insert(&mut self, id: AppId, name: &str, target: Target) {
        let can_reveal = matches!(target, Target::File(_));
        self.entries.entry(id.clone()).or_insert_with(|| {
            (
                AppEntry {
                    id,
                    name: name.to_owned(),
                    can_reveal,
                },
                target,
            )
        });
    }
    pub fn package(&mut self, id: &str, name: &str) {
        self.insert(
            AppId(format!("package:{id}")),
            name,
            Target::Package(id.into()),
        )
    }
    pub fn bundle(&mut self, path: PathBuf, name: &str, bundle_id: Option<&str>) {
        let fallback = AppId(format!("path:{}", path.display()));
        let native = bundle_id.filter(|s| !s.is_empty());
        // A later native registration can upgrade an earlier path-only one.
        if !self.paths.insert(path.clone())
            && (native.is_none() || self.entries.remove(&fallback).is_none())
        {
            return;
        }
        let id = native
            .map(|id| AppId(format!("bundle:{id}")))
            .unwrap_or(fallback);
        self.insert(id, name, Target::File(path));
    }
    pub fn executable(&mut self, path: PathBuf, name: &str) {
        self.bundle(path, name, None)
    }
    pub fn shortcut(&mut self, path: &Path, name: &str, arguments: &str) {
        if !arguments.is_empty()
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            return;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            return;
        };
        if matches!(
            stem.to_ascii_lowercase().as_str(),
            "cmd"
                | "powershell"
                | "powershell_ise"
                | "pwsh"
                | "wscript"
                | "cscript"
                | "mshta"
                | "rundll32"
                | "regsvr32"
                | "wsl"
                | "bash"
                | "sh"
                | "conhost"
                | "explorer"
        ) {
            return;
        }
        self.executable(path.to_owned(), name)
    }
    pub fn catalog(&self) -> Catalog {
        Catalog::new(self.entries.values().map(|(entry, _)| entry.clone()))
    }
}

/// One monitor owns these snapshots for exactly one configured set of
/// directories. A replacement monitor never inherits revoked registrations.
pub struct PortableRoots {
    roots: Vec<(PathBuf, Registrations)>,
    unavailable: usize,
}

impl PortableRoots {
    pub fn new(paths: &[PathBuf]) -> Self {
        Self {
            roots: paths
                .iter()
                .map(|p| (p.clone(), Registrations::default()))
                .collect(),
            unavailable: 0,
        }
    }

    pub fn unavailable(&self) -> usize {
        self.unavailable
    }

    fn refresh(
        &mut self,
        apps: &mut Registrations,
        scan: impl Fn(&mut Registrations, &Path) -> Result<(), ScanError>,
    ) {
        self.unavailable = 0;
        for (path, previous) in &mut self.roots {
            let mut current = Registrations::default();
            if scan(&mut current, path).is_ok() {
                *previous = current;
            } else {
                self.unavailable += 1;
            }
            // Portable sources contribute only bundles and executables.
            // Reapply native identity and path deduplication in source order.
            for (entry, target) in previous.entries.values() {
                if let Target::File(path) = target {
                    apps.bundle(
                        path.clone(),
                        &entry.name,
                        entry.id.0.strip_prefix("bundle:"),
                    );
                }
            }
        }
    }
}

/// A worker builds its own target map. Publish the entire Discovery with
/// the matching catalog only after the UI accepts the scan generation.
#[derive(Default)]
pub struct Discovery(RwLock<BTreeMap<AppId, Target>>);

impl Discovery {
    /// Worker entry point. Check cancellation after native validation, immediately
    /// before asking the OS to act on this snapshot.
    pub fn dispatch(
        &self,
        id: &AppId,
        action: AppAction,
        precise: bool,
        current: impl Fn(DispatchStage) -> bool,
    ) -> Result<Receipt, ActionError> {
        let target = self.target(id).ok_or(ActionError::Unavailable)?;
        launch::dispatch(id, target, action, precise, current)?;
        Ok(Receipt {
            id: id.clone(),
            action,
        })
    }

    pub fn scan(&self, paths: &[PathBuf]) -> Result<Catalog, ScanError> {
        self.refresh(&mut PortableRoots::new(paths), true)
    }
    pub fn scan_roots(&self, paths: &[PathBuf]) -> Result<Catalog, ScanError> {
        self.refresh(&mut PortableRoots::new(paths), false)
    }
    pub fn valid_root(path: &Path) -> bool {
        catalog::local(path) && path.parent().is_some() && path.is_dir()
    }
    pub fn standard_roots() -> Vec<PathBuf> {
        catalog::roots()
    }
    pub fn refresh(
        &self,
        roots: &mut PortableRoots,
        installed: bool,
    ) -> Result<Catalog, ScanError> {
        let apps = catalog::scan(roots, installed)?;
        if !installed && roots.unavailable > 0 && roots.unavailable == roots.roots.len() {
            return Err(ScanError);
        }
        let catalog = apps.catalog();
        *self.0.write().unwrap() = apps
            .entries
            .into_iter()
            .map(|(id, (_, target))| (id, target))
            .collect();
        Ok(catalog)
    }
    pub fn target(&self, id: &AppId) -> Option<Target> {
        self.0.read().unwrap().get(id).cloned()
    }
    pub fn icon(&self, id: &AppId) -> Option<IconBytes> {
        catalog::icon(self.target(id)?)
    }
}

// A pre-order iterator can open a directory before yielding its entry.
// Check the path before inspection and descent, including the root itself.
fn visit(
    root: &Path,
    local: impl Fn(&Path) -> bool,
    mut inspect: impl FnMut(&Path) -> bool,
) -> Result<(), ScanError> {
    if !local(root) || root.parent().is_none() || !root.is_dir() {
        return Err(ScanError);
    }
    let mut pending = vec![root.to_owned()];
    while let Some(path) = pending.pop() {
        if (path != root && !local(&path)) || inspect(&path) || (path != root && !path.is_dir()) {
            continue;
        }
        let entries = match path.read_dir() {
            Ok(entries) => entries,
            Err(_) if path != root => continue,
            Err(_) => return Err(ScanError),
        };
        let mut children = Vec::new();
        for entry in entries {
            match entry {
                Ok(child) => children.push(child.path()),
                Err(_) if path != root => continue,
                Err(_) => return Err(ScanError),
            }
        }
        children.sort_unstable();
        pending.extend(children.into_iter().rev());
    }
    Ok(())
}
