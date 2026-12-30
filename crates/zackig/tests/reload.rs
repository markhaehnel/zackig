use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    fs,
    rc::Rc,
};
use zackig::{ConfigFile, Runtime, SettingsBackend};
use zackig_core::{Appearance, Config, Display, Host, Shortcut};

#[derive(Default, Clone)]
struct Keys {
    active: Rc<RefCell<HashSet<Shortcut>>>,
    login: Rc<Cell<bool>>,
    deny_login: Rc<Cell<bool>>,
    deny_release: Rc<Cell<Option<Shortcut>>>,
    loses_delivery: Rc<Cell<bool>>,
    login_gate: Rc<RefCell<Option<async_channel::Receiver<()>>>>,
}
impl Keys {
    fn registered(&self, key: Shortcut) -> bool {
        self.active.borrow().contains(&key)
    }
}
impl SettingsBackend for Keys {
    fn reserve(&self, key: Shortcut) -> bool {
        self.active.borrow_mut().insert(key)
    }
    fn release(&self, key: Shortcut) -> bool {
        if self.deny_release.get() == Some(key) {
            if self.loses_delivery.get() {
                self.active.borrow_mut().remove(&key);
            }
            return false;
        }
        self.active.borrow_mut().remove(&key)
    }
    fn recover(&self, key: Shortcut) -> bool {
        self.registered(key) || self.reserve(key)
    }
    async fn login(&self, enable: bool) -> bool {
        let wait = self.login_gate.borrow().clone();
        if let Some(wait) = wait {
            wait.recv().await.unwrap();
        }
        if self.deny_login.get() {
            return false;
        }
        self.login.set(enable);
        true
    }
}

#[test]
fn currency_defaults_on_and_respects_opt_out() {
    for host in [Host::MacOS, Host::Windows] {
        assert!(Config::parse("", host).unwrap().currency_enabled);
        let disabled = Config::parse("[currency]\nenabled=false", host).unwrap();
        assert!(!disabled.currency_enabled);
    }
}

#[test]
fn atomic_reload() {
    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile::create(dir.path()).unwrap();
    let old = file.read().unwrap();
    assert_eq!(old.hotkey, Config::parse("", Host::MacOS).unwrap().hotkey);
    assert_eq!(old.display, Display::Primary);
    assert_eq!(old.theme, Appearance::System);
    assert_eq!(
        (old.restore_timeout_seconds, old.history_size, old.precision),
        (30, 50, 10)
    );
    assert!(!old.launch_at_login && old.currency_enabled && !old.precise_window_control);
    assert_eq!(old.output_locale, "system");
    assert_eq!(old.clipboard_locale, "system");
    let keys = Keys::default();
    let mut runtime = Runtime::new(keys.clone());
    runtime.reload(old.clone()).unwrap();
    let tmp = dir.path().join("replacement");
    fs::write(
        &tmp,
        "[appearance]\ntheme='dark'\n[general]\nhotkey='Ctrl+Alt+Shift+K'\nlaunch_at_login=true",
    )
    .unwrap();
    fs::rename(tmp, file.path()).unwrap();
    let next = ConfigFile::create(dir.path()).unwrap().read().unwrap();
    assert_eq!(next.theme, Appearance::Dark);
    assert!(keys.reserve(next.hotkey));
    assert_eq!(runtime.reload(next.clone()).unwrap_err().line, 4);
    assert_eq!(runtime.config(), &old);
    assert!(keys.registered(old.hotkey));
    assert!(!keys.login.get());
    assert!(keys.release(next.hotkey));
    keys.deny_login.set(true);
    assert!(runtime.reload(next.clone()).is_err());
    assert!(!keys.registered(next.hotkey));
    assert!(keys.registered(old.hotkey));
    assert_eq!(runtime.config(), &old);
    keys.deny_login.set(false);
    keys.deny_release.set(Some(old.hotkey));
    assert!(runtime.reload(next.clone()).is_err());
    assert_eq!(runtime.config(), &old);
    assert!(!keys.login.get());
    assert!(keys.registered(old.hotkey));
    assert!(!keys.registered(next.hotkey));
    keys.deny_release.set(None);
    runtime.reload(next.clone()).unwrap();
    assert_eq!(runtime.config(), &next);
    assert!(!keys.registered(old.hotkey));
    assert!(keys.login.get());
    drop(runtime);
    assert!(!keys.registered(next.hotkey));
}

#[test]
fn atomic_reload_validation() {
    let text =
        "[aliases]\nTerm='Shared'\n[macos.aliases]\nTerm='Rio'\n[windows.window]\ndisplay='cursor'";
    let mac = Config::parse(text, Host::MacOS).unwrap();
    assert_eq!(mac.aliases["term"], "Rio");
    let win = Config::parse(text, Host::Windows).unwrap();
    assert_eq!(win.aliases["term"], "Shared");
    assert_eq!(win.display, Display::Cursor);
    for text in [
        "[aliases]\nV='One'\n' v '='Two'",
        "[aliases]\n'é'='One'\n'e\u{301}'='Two'",
        "[search]\nhistory_size=-1",
        "[aliases]\nterm='One'\n[windows.aliases]\nTERM='Two'",
        "[calculator]\noutput_locale='en!!'",
        "[macos]\nprecise_window_control=0",
        "[applications]\nexclude=['Good',2]",
        "[general]\nhotkey='x'",
        "[calculator]\nprecision=0",
        "[windows.window]\ndisplay='wrong'",
        "[appearance]\ntheme='secret",
        "[currency]\nenabled=1",
        "[general]\nlaunch_at_logon=true",
    ] {
        let diagnostic = Config::parse(text, Host::MacOS).unwrap_err();
        assert!(
            diagnostic.line >= 2 && diagnostic.column >= 1,
            "{diagnostic:?}"
        );
        assert!(!diagnostic.message.contains("secret"));
    }
}

#[test]
fn atomic_reload_retention() {
    use std::time::Duration;
    use zackig_core::{Direction, Event, Session};
    let mut session = Session::default();
    let now = Duration::from_secs(8);
    session.apply(Event::Open(None), now);
    session.edit("first".into());
    session.apply(Event::Completed { restore: false }, now);
    session.apply(Event::Open(None), now);
    session.edit("draft".into());
    session.apply(Event::Escape, now);
    let (id, deadline) = session.configure(Duration::ZERO, 0).unwrap();
    assert_eq!(deadline, now);
    session.apply(Event::Expire(id), now);
    session.apply(Event::Open(None), now);
    assert_eq!(session.query(), "");
    assert!(!session.navigate(Direction::Up));
}

#[test]
fn failed_release_restores_delivery() {
    let keys = Keys::default();
    let mut runtime = Runtime::new(keys.clone());
    let old = Config::default();
    runtime.reload(old.clone()).unwrap();
    let next = Config::parse("[general]\nhotkey='Ctrl+Alt+J'", Host::MacOS).unwrap();
    keys.deny_release.set(Some(old.hotkey));
    keys.loses_delivery.set(true);
    assert!(runtime.reload(next.clone()).is_err());
    assert_eq!(runtime.config(), &old);
    assert!(
        keys.registered(old.hotkey),
        "failed release must restore event delivery"
    );
    assert!(!keys.registered(next.hotkey));
    keys.deny_release.set(None);
}

#[test]
fn login_apply_and_rollback_yield_with_ui_binding_intact() {
    use std::{
        pin::pin,
        task::{Context, Poll, Waker},
    };
    let keys = Keys::default();
    let mut runtime = Runtime::new(keys.clone());
    let old = Config::default();
    runtime.reload(old.clone()).unwrap();
    let next = Config::parse(
        "[general]\nhotkey='Ctrl+Alt+J'\nlaunch_at_login=true",
        Host::MacOS,
    )
    .unwrap();
    let (resume, wait) = async_channel::bounded(1);
    keys.login_gate.replace(Some(wait));
    keys.deny_release.set(Some(old.hotkey));
    {
        let mut cx = Context::from_waker(Waker::noop());
        let mut reload = pin!(runtime.reload_async(next.clone()));
        assert!(reload.as_mut().poll(&mut cx).is_pending());
        assert!(keys.registered(old.hotkey) && keys.registered(next.hotkey));
        assert!(!keys.login.get());
        resume.try_send(()).unwrap();
        assert!(reload.as_mut().poll(&mut cx).is_pending());
        assert!(keys.registered(old.hotkey) && !keys.registered(next.hotkey));
        assert!(keys.login.get());
        resume.try_send(()).unwrap();
        assert!(matches!(reload.as_mut().poll(&mut cx), Poll::Ready(Err(_))));
    }
    assert_eq!(runtime.config(), &old);
    assert!(!keys.login.get());
    keys.deny_release.set(None);
}

#[test]
fn quit_drains_paused_rollback_before_releasing_runtime() {
    use std::{
        pin::pin,
        task::{Context, Poll, Waker},
    };
    let keys = Keys::default();
    let mut runtime = Runtime::new(keys.clone());
    let old = Config::default();
    runtime.reload(old.clone()).unwrap();
    let next = Config::parse(
        "[general]\nhotkey='Ctrl+Alt+J'\nlaunch_at_login=true",
        Host::MacOS,
    )
    .unwrap();
    let (resume, wait) = async_channel::bounded(1);
    keys.login_gate.replace(Some(wait));
    keys.deny_release.set(Some(old.hotkey));
    let reloads = zackig::Reloads::default();
    let mut cx = Context::from_waker(Waker::noop());
    let mut work = Box::pin(reloads.apply(runtime, next.clone()));
    resume.try_send(()).unwrap();
    assert!(work.as_mut().poll(&mut cx).is_pending());
    assert!(keys.login.get());
    assert!(keys.registered(old.hotkey) && !keys.registered(next.hotkey));

    drop(work); // The foreground watch task is cancelled first.
    let mut shutdown = pin!(reloads.shutdown());
    assert!(shutdown.as_mut().poll(&mut cx).is_pending());
    assert!(keys.registered(old.hotkey));
    let mut edit = pin!(reloads.apply(Runtime::new(keys.clone()), next.clone()));
    assert!(matches!(edit.as_mut().poll(&mut cx), Poll::Ready(None)));
    assert!(!keys.registered(next.hotkey));

    keys.deny_release.set(None);
    resume.try_send(()).unwrap();
    assert!(shutdown.as_mut().poll(&mut cx).is_ready());
    assert!(!keys.login.get());
    assert!(!keys.registered(old.hotkey));
}
