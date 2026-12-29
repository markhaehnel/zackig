use notify::{RecursiveMode, Watcher};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
use zackig_core::{Config, Diagnostic, Host, Shortcut};

#[derive(Clone)]
pub struct ConfigFile {
    path: PathBuf,
    pub(crate) manage_login: bool,
}

impl ConfigFile {
    pub fn user() -> io::Result<Self> {
        let dir = dirs::config_dir()
            .ok_or_else(|| io::Error::other("Missing config directory"))?
            .join("Zackig");
        let mut file = Self::create(&dir)?;
        file.manage_login = true;
        Ok(file)
    }

    /// Explicit directories are isolated profiles without OS login integration.
    pub fn create(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join("config.toml");
        match File::create_new(&path) {
            Ok(mut file) => file.write_all(include_bytes!("../assets/config.toml"))?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
        Ok(Self {
            path,
            manage_login: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read(&self) -> Result<Config, Diagnostic> {
        let text = fs::read_to_string(&self.path)
            .map_err(|_| Diagnostic::file("Cannot read config.toml as UTF-8."))?;
        Config::parse(
            &text,
            if cfg!(windows) {
                Host::Windows
            } else {
                Host::MacOS
            },
        )
    }

    /// Watch the parent so an editor replacing the inode cannot detach us.
    pub(crate) fn watch(
        &self,
    ) -> notify::Result<(notify::RecommendedWatcher, async_channel::Receiver<()>)> {
        let (tx, rx) = async_channel::bounded(1);
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.is_ok_and(|e| {
                    !e.kind.is_access()
                        && (e.paths.is_empty()
                            || e.paths
                                .iter()
                                .any(|p| p.file_name() == Some("config.toml".as_ref())))
                }) {
                    let _ = tx.try_send(());
                }
            })?;
        watcher.watch(self.path.parent().unwrap(), RecursiveMode::NonRecursive)?;
        Ok((watcher, rx))
    }
}

pub trait SettingsBackend {
    fn reserve(&self, key: Shortcut) -> bool;
    fn release(&self, key: Shortcut) -> bool;
    fn login(&self, enabled: bool) -> bool;
}

pub struct Runtime<B: SettingsBackend> {
    backend: B,
    config: Config,
    bound: bool,
}

impl<B: SettingsBackend> Runtime<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            config: Config::default(),
            bound: false,
        }
    }
    pub(crate) fn initial_login(&mut self, enabled: bool) {
        self.config.launch_at_login = enabled;
    }
    pub fn config(&self) -> &Config {
        &self.config
    }
    pub(crate) fn binding(&self) -> Option<Shortcut> {
        self.bound.then_some(self.config.hotkey)
    }

    pub fn reload(&mut self, next: Config) -> Result<(), Diagnostic> {
        let changed = self.binding() != Some(next.hotkey);
        let login_changed = self.config.launch_at_login != next.launch_at_login;
        if changed && !self.backend.reserve(next.hotkey) {
            return Err(next.shortcut_error);
        }
        if login_changed && !self.backend.login(next.launch_at_login) {
            if changed && !self.backend.release(next.hotkey) {
                return Err(Diagnostic::file(
                    "Shortcut rollback failed. Restart Zackig.",
                ));
            }
            return Err(next.login_error);
        }
        if changed && self.bound && !self.backend.release(self.config.hotkey) {
            let released = self.backend.release(next.hotkey);
            let restored = !login_changed || self.backend.login(self.config.launch_at_login);
            if !released || !restored {
                return Err(Diagnostic::file("Rollback failed. Restart Zackig."));
            }
            return Err(Diagnostic::file("Cannot release previous shortcut."));
        }
        self.bound = true;
        self.config = next;
        Ok(())
    }
}

impl<B: SettingsBackend> Drop for Runtime<B> {
    fn drop(&mut self) {
        if let Some(key) = self.binding()
            && !self.backend.release(key)
        {
            eprintln!("Cannot release shortcut.");
        }
    }
}

use global_hotkey::{GlobalHotKeyManager, hotkey::HotKey};

pub(crate) struct NativeSettings {
    pub manager: Option<GlobalHotKeyManager>,
    pub manage_login: bool,
}

pub(crate) fn native_key(key: Shortcut) -> HotKey {
    HotKey::new(Some(key.modifiers), key.key)
}

impl SettingsBackend for NativeSettings {
    fn reserve(&self, key: Shortcut) -> bool {
        self.manager
            .as_ref()
            .is_some_and(|m| m.register(native_key(key)).is_ok())
    }
    fn release(&self, key: Shortcut) -> bool {
        self.manager
            .as_ref()
            .is_some_and(|m| m.unregister(native_key(key)).is_ok())
    }
    fn login(&self, enabled: bool) -> bool {
        self.manage_login && zackig_platform::set_login(enabled).is_ok()
    }
}
