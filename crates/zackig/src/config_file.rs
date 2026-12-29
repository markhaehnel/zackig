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
    ) -> notify::Result<(
        notify::RecommendedWatcher,
        async_channel::Receiver<ConfigEvent>,
    )> {
        let (tx, rx) = async_channel::bounded(1);
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                config_event(event, &tx);
            })?;
        watcher.watch(self.path.parent().unwrap(), RecursiveMode::NonRecursive)?;
        Ok((watcher, rx))
    }
}

pub trait SettingsBackend {
    fn reserve(&self, key: Shortcut) -> bool;
    fn release(&self, key: Shortcut) -> bool;
    /// Called only if release reported failure. Return true only if
    /// delivery for the original binding remains available or was restored.
    fn recover(&self, key: Shortcut) -> bool;
    fn login(&self, enabled: bool) -> impl Future<Output = bool>;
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

    /// Blocking convenience for synchronous consumers. The shell uses reload_async.
    pub fn reload(&mut self, next: Config) -> Result<(), Diagnostic> {
        gpui_kit::block_on(self.reload_async(next))
    }

    pub async fn reload_async(&mut self, next: Config) -> Result<(), Diagnostic> {
        let changed = self.binding() != Some(next.hotkey);
        let login_changed = self.config.launch_at_login != next.launch_at_login;
        if changed && !self.backend.reserve(next.hotkey) {
            return Err(next.shortcut_error);
        }
        if login_changed && !self.backend.login(next.launch_at_login).await {
            if changed && !self.backend.release(next.hotkey) {
                return Err(Diagnostic::file(
                    "Shortcut rollback failed. Restart Zackig.",
                ));
            }
            return Err(next.login_error);
        }
        if changed && self.bound && !self.backend.release(self.config.hotkey) {
            self.bound = self.backend.recover(self.config.hotkey);
            let released = self.backend.release(next.hotkey);
            let restored = !login_changed || self.backend.login(self.config.launch_at_login).await;
            if !self.bound || !released || !restored {
                return Err(Diagnostic::file("Rollback failed. Restart Zackig."));
            }
            return Err(Diagnostic::file("Cannot release previous shortcut."));
        }
        self.bound = true;
        self.config = next;
        Ok(())
    }
}

type Outcome<B> = (Runtime<B>, Result<(), Diagnostic>);
type Transaction<B> = std::pin::Pin<Box<dyn Future<Output = Outcome<B>>>>;

enum ReloadState<B: SettingsBackend> {
    Idle,
    Applying(Transaction<B>),
    Stopped,
}

/// The foreground watcher normally drives the transaction. Shutdown can
/// take over the same future, even after the watch task has been cancelled.
pub struct Reloads<B: SettingsBackend>(std::cell::RefCell<ReloadState<B>>);

impl<B: SettingsBackend> Default for Reloads<B> {
    fn default() -> Self {
        Self(std::cell::RefCell::new(ReloadState::Idle))
    }
}

impl<B: SettingsBackend + 'static> Reloads<B> {
    pub async fn apply(&self, mut runtime: Runtime<B>, next: Config) -> Option<Outcome<B>> {
        if !matches!(*self.0.borrow(), ReloadState::Idle) {
            return None;
        }
        self.0.replace(ReloadState::Applying(Box::pin(async move {
            let result = runtime.reload_async(next).await;
            (runtime, result)
        })));
        std::future::poll_fn(|cx| {
            let mut state = self.0.borrow_mut();
            let ReloadState::Applying(work) = &mut *state else {
                return std::task::Poll::Ready(None);
            };
            let outcome = std::task::ready!(work.as_mut().poll(cx));
            *state = ReloadState::Idle;
            std::task::Poll::Ready(Some(outcome))
        })
        .await
    }

    pub async fn shutdown(&self) {
        if let ReloadState::Applying(work) = self.0.replace(ReloadState::Stopped) {
            let (_runtime, result) = work.await;
            if let Err(error) = result {
                eprintln!("Configuration rejected at shutdown: {}", error.message);
            }
        }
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

#[cfg(windows)]
use global_hotkey::GlobalHotKeyManager;
use global_hotkey::{GlobalHotKeyEvent, hotkey::HotKey};
#[cfg(target_os = "macos")]
use zackig_platform::ShortcutManager as GlobalHotKeyManager;

pub(crate) struct NativeSettings {
    manager: Option<GlobalHotKeyManager>,
    manage_login: bool,
    executor: gpui_kit::BackgroundExecutor,
}

impl NativeSettings {
    pub fn new(
        tx: async_channel::Sender<GlobalHotKeyEvent>,
        manage_login: bool,
        executor: gpui_kit::BackgroundExecutor,
    ) -> Self {
        #[cfg(windows)]
        let manager = {
            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                let _ = tx.try_send(event);
            }));
            GlobalHotKeyManager::new().ok()
        };
        #[cfg(target_os = "macos")]
        let manager = GlobalHotKeyManager::new(move |id, down| {
            use global_hotkey::HotKeyState;
            let state = if down {
                HotKeyState::Pressed
            } else {
                HotKeyState::Released
            };
            let _ = tx.try_send(GlobalHotKeyEvent { id, state });
        });
        Self {
            manager,
            manage_login,
            executor,
        }
    }
}

pub(crate) fn native_key(key: Shortcut) -> HotKey {
    HotKey::new(Some(key.modifiers), key.key)
}

impl SettingsBackend for NativeSettings {
    fn reserve(&self, key: Shortcut) -> bool {
        let Some(manager) = &self.manager else {
            return false;
        };
        #[cfg(windows)]
        return manager.register(native_key(key)).is_ok();
        #[cfg(target_os = "macos")]
        return manager.register(key, native_key(key).id());
    }
    fn release(&self, key: Shortcut) -> bool {
        let Some(manager) = &self.manager else {
            return false;
        };
        #[cfg(windows)]
        return manager.unregister(native_key(key)).is_ok();
        #[cfg(target_os = "macos")]
        return manager.unregister(native_key(key).id());
    }
    fn recover(&self, key: Shortcut) -> bool {
        let Some(manager) = &self.manager else {
            return false;
        };
        #[cfg(target_os = "macos")]
        return manager.contains(native_key(key).id());
        // global-hotkey on Windows retains event delivery on UnregisterHotKey failure.
        #[cfg(windows)]
        {
            let _ = (manager, key);
            true
        }
    }
    async fn login(&self, enabled: bool) -> bool {
        self.manage_login
            && self
                .executor
                .spawn(async move { zackig_platform::set_login(enabled).is_ok() })
                .await
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum ConfigEvent {
    Changed,
    WatchError,
}

fn config_event(event: notify::Result<notify::Event>, tx: &async_channel::Sender<ConfigEvent>) {
    let Ok(event) = event else {
        // Preserve the warning even when an edit already queued a reload.
        let _ = tx.force_send(ConfigEvent::WatchError);
        return;
    };
    if event.need_rescan()
        || (!event.kind.is_access()
            && (event.paths.is_empty()
                || event
                    .paths
                    .iter()
                    .any(|p| p.file_name() == Some("config.toml".as_ref()))))
    {
        let _ = tx.try_send(ConfigEvent::Changed);
    }
}

#[test]
fn watcher_error_requests_rescan() {
    let (tx, rx) = async_channel::bounded(1);
    for queued in [false, true] {
        if queued {
            tx.try_send(ConfigEvent::Changed).unwrap();
        }
        config_event(Err(notify::Error::generic("failed")), &tx);
        assert_eq!(rx.try_recv(), Ok(ConfigEvent::WatchError));
    }
}
