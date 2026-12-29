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
use macos::window;
#[cfg(windows)]
mod windows;
pub use window::NativeDesktop;
#[cfg(windows)]
use windows::window;

pub trait Desktop {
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
