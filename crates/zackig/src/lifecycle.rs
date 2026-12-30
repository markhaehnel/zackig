use crate::{
    ConfigFile, Panel, Reloads, Runtime,
    config_file::{ConfigEvent, NativeSettings, native_key},
};
use global_hotkey::HotKeyState;
use gpui_kit::component::ThemeMode;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, Context, Entity, Styled, Subscription, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, base::Root, px, rgba, size,
};
use std::{
    io,
    time::{Duration, Instant},
};
use zackig_core::{Appearance, Diagnostic, Shortcut};
use zackig_core::{Effect, Event, Failure};
use zackig_platform::{Desktop, Instance, NativeDesktop};

/// Isolated desktop harness. Never enumerate the user's apps.
pub fn start(
    cx: &mut App,
    instance: Instance,
    file: ConfigFile,
) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Panel>)>> {
    open(cx, instance, file, None)
}

pub fn start_resident(
    cx: &mut App,
    instance: Instance,
    file: ConfigFile,
    data: std::path::PathBuf,
    cache: Option<crate::AppCache>,
) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Panel>)>> {
    cx.spawn(async move |cx| {
        let mut index = cx
            .background_executor()
            .spawn(async move { crate::Index::open(&data) })
            .await;
        index.cache = cache;
        cx.update(|cx| open(cx, instance, file, Some(index))).await
    })
}

fn open(
    cx: &mut App,
    instance: Instance,
    file: ConfigFile,
    index: Option<crate::Index>,
) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Panel>)>> {
    #[cfg(target_os = "macos")]
    cx.set_activation_policy(gpui_kit::ActivationPolicy::Accessory);
    let bounds = Bounds::centered(
        None,
        size(
            px(zackig_core::PANEL_WIDTH as f32),
            px(zackig_core::FIELD_HEIGHT as f32),
        ),
        cx,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        window_background: WindowBackgroundAppearance::Transparent,
        is_movable: false,
        is_minimizable: false,
        kind: gpui_kit::WindowKind::PopUp,
        is_resizable: false,
        show: false,
        focus: false,
        ..Default::default()
    };
    let (ready, installed) = async_channel::bounded(1);
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| {
            let mut panel = Panel::new(window, cx);
            panel.install(instance, file, ready, window, cx);
            if let Some(index) = index {
                panel.index = index;
                panel.discover = true;
                panel.rates.resident = true;
            }
            panel
        })
    });
    cx.spawn(async move |cx| {
        let result = opened.await?;
        cx.update(|cx| {
            result.0.update(cx, |_, window, cx| {
                Root::update(window, cx, |root, _, cx| {
                    // The launcher paints its own rounded surface over the clear window.
                    root.style().background = Some(rgba(0).into());
                    cx.notify();
                });
            })
        })?;
        installed.recv().await?;
        Ok(result)
    })
}

fn tray(tx: async_channel::Sender<String>) -> gpui_kit::Result<tray_icon::TrayIcon> {
    use tray_icon::{
        Icon, TrayIconBuilder,
        menu::{Menu, MenuEvent, MenuItem},
    };
    let menu = Menu::with_items(&[
        &MenuItem::with_id("config", "Open Config", true, None),
        &MenuItem::with_id("licenses", "Licenses", true, None),
        &MenuItem::with_id("quit", "Quit Zackig", true, None),
    ])?;
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event.id.0);
    })));
    // A compact Z. macOS recolors the alpha mask for the menu bar.
    let mut pixels = vec![0; 16 * 16 * 4];
    for y in 2..14 {
        for x in 2..14 {
            if !(4..12).contains(&y) || (14..=16).contains(&(x + y)) {
                let i = 4 * (16 * y + x);
                pixels[i..i + 4].copy_from_slice(&[50, 145, 250, 255]);
            }
        }
    }
    let icon = Icon::from_rgba(pixels, 16, 16)?;
    let builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Zackig")
        .with_menu_on_left_click(true);
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon);
    #[cfg(windows)]
    let builder = builder.with_icon(icon);
    Ok(builder.build()?)
}

#[cfg(target_os = "macos")]
struct Reveal {
    from: f64,
    height: f64,
    target: f64,
    start: Instant,
}

#[cfg(target_os = "macos")]
impl Reveal {
    fn new(height: f64, start: Instant) -> Self {
        Self {
            from: height,
            height,
            target: height,
            start,
        }
    }

    fn advance(&mut self, target: f64, now: Instant, reduce: bool) {
        if self.target != target {
            self.from = self.height;
            self.target = target;
            self.start = now;
        }
        let t = now.duration_since(self.start).as_secs_f64() / 0.145;
        self.height = if reduce || t >= 1. {
            target
        } else {
            (self.from + (target - self.from) * (1. - (1. - t).powi(3))).round()
        };
    }
}

pub(crate) struct Lifecycle {
    #[cfg(windows)]
    _foreground: zackig_platform::ForegroundTracker,
    expiry: Option<Task<()>>,
    start: Instant,
    pub(crate) desktop: NativeDesktop,
    area: Option<zackig_core::WorkArea>,
    #[cfg(target_os = "macos")]
    reveal: Option<Reveal>,
    binding: Option<Shortcut>,
    reloads: std::rc::Rc<Reloads<NativeSettings>>,
    watch_task: Task<()>,
    config_path: std::path::PathBuf,
    diagnostic: Option<Diagnostic>,
    pub(crate) watch_failed: bool,
    _instance: Option<Instance>,
    _tray: Option<tray_icon::TrayIcon>,
    _watch: Option<notify::RecommendedWatcher>,
    activation: Option<Subscription>,
}

impl Panel {
    pub fn shortcut_registered(&self) -> bool {
        self.lifecycle.as_ref().is_some_and(|l| l.binding.is_some())
    }

    pub fn config_error(&self) -> Option<&Diagnostic> {
        self.lifecycle.as_ref()?.diagnostic.as_ref()
    }

    pub fn display(&self) -> zackig_core::Display {
        self.display
    }

    pub(crate) fn open_config(&self, cx: &mut Context<Self>) {
        let Some(life) = &self.lifecycle else { return };
        let path = life.config_path.clone();
        cx.background_executor()
            .spawn(async move {
                if zackig_platform::open_config(&path).is_err() {
                    eprintln!("Cannot open config.toml.");
                }
            })
            .detach();
    }

    fn publish_config(
        &mut self,
        runtime: &Runtime<NativeSettings>,
        result: Result<(), Diagnostic>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(life) = &mut self.lifecycle else {
            return;
        };
        let previous = life.binding;
        life.binding = runtime.binding();
        if previous != life.binding {
            self.session.apply(Event::Released, life.start.elapsed());
        }
        match result {
            Ok(()) => {
                life.diagnostic = None;
                let config = runtime.config();
                let theme = match config.theme {
                    Appearance::System => None,
                    Appearance::Light => Some(ThemeMode::Light),
                    Appearance::Dark => Some(ThemeMode::Dark),
                };
                let deadline = self.session.configure(
                    Duration::from_secs(config.restore_timeout_seconds.into()),
                    config.history_size,
                );
                self.configure_panel(config, theme, window, cx);
                if let Some((id, at)) = deadline {
                    self.expire_at(id, at, window, cx);
                }
            }
            Err(error) => {
                eprintln!(
                    "config.toml {}:{} {}",
                    error.line, error.column, error.message
                );
                life.diagnostic = Some(error);
            }
        }
        if self.discover {
            self.monitor(&runtime.config().additional_paths, cx);
        }
        cx.notify();
    }

    fn install(
        &mut self,
        instance: Instance,
        file: ConfigFile,
        ready: async_channel::Sender<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (tx, rx) = async_channel::unbounded();
        let (menu_tx, menu_rx) = async_channel::unbounded();
        let tray = tray(menu_tx)
            .map_err(|_| eprintln!("Cannot create Zackig menu."))
            .ok();
        let (watch, mut changes) = match file.watch() {
            Ok((watch, events)) => (Some(watch), Some(events)),
            Err(_) => {
                eprintln!("Cannot watch config.toml. Restart Zackig after editing.");
                (None, None)
            }
        };
        let mut runtime = Runtime::new(NativeSettings::new(
            tx,
            file.manage_login,
            cx.background_executor().clone(),
        ));
        let config_path = file.path().to_owned();
        // One foreground task owns the manager. While login work runs on
        // the background executor, key dispatch keeps the previous binding.
        let reloads = std::rc::Rc::new(Reloads::default());
        let transactions = reloads.clone();
        let watch_task = cx.spawn_in(window, async move |panel, cx| {
            let manage = file.manage_login;
            if manage {
                runtime.initial_login(
                    cx.background_executor()
                        .spawn(async { zackig_platform::owns_login() })
                        .await,
                );
            }
            let mut first = Some(ready);
            let mut watch_failed = changes.is_none();
            loop {
                let input = file.clone();
                let next = cx
                    .background_executor()
                    .spawn(async move { input.read() })
                    .await;
                let result = match next {
                    Ok(next) => {
                        let Some((current, result)) = transactions.apply(runtime, next).await
                        else {
                            break;
                        };
                        runtime = current;
                        result
                    }
                    Err(error) => Err(error),
                };
                if panel
                    .update_in(cx, |panel, window, cx| {
                        if let Some(life) = &mut panel.lifecycle {
                            life.watch_failed = watch_failed;
                        }
                        panel.publish_config(&runtime, result, window, cx);
                        if !panel.shortcut_registered() {
                            panel.ensure_manual_recovery(window, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                if let Some(ready) = first.take() {
                    let _ = ready.try_send(());
                }
                let Some(events) = &changes else {
                    // Retain the binding even if the directory cannot be watched.
                    std::future::pending::<()>().await;
                    break;
                };
                let Ok(event) = events.recv().await else {
                    watch_failed = true;
                    changes = None;
                    continue;
                };
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let pending = events.try_recv();
                watch_failed =
                    event == ConfigEvent::WatchError || pending == Ok(ConfigEvent::WatchError);
            }
        });
        let desktop = NativeDesktop::new(window).expect("Expected a native GPUI window");
        #[cfg(target_os = "macos")]
        let desktop = {
            let mut desktop = desktop;
            desktop.install_glass(f64::from(crate::panel_style::GLASS_RADIUS));
            desktop
        };
        self.lifecycle = Some(Lifecycle {
            #[cfg(windows)]
            _foreground: zackig_platform::ForegroundTracker::install(),
            expiry: None,
            start: Instant::now(),
            desktop,
            binding: None,
            reloads,
            watch_task,
            config_path,
            diagnostic: None,
            watch_failed: watch.is_none(),
            _instance: Some(instance),
            _tray: tray,
            _watch: watch,
            area: None,
            #[cfg(target_os = "macos")]
            reveal: None,
            activation: None,
        });
        // AppKit resizes synchronously while GPUI may already be updating
        // this window. Reconcile a missed callback before the next layout.
        #[cfg(target_os = "macos")]
        cx.observe_in(&cx.entity(), window, |panel, _, window, cx| {
            let rows = panel.layout_rows();
            let Some(life) = &mut panel.lifecycle else {
                return;
            };
            let Some(area) = life.area else { return };
            let Some(reveal) = &mut life.reveal else {
                return;
            };
            let rect = zackig_core::layout(area, rows);
            if reveal.target != rect.height || reveal.height != reveal.target {
                let reduce = cx.reduce_motion() || life.desktop.reduce_motion();
                reveal.advance(rect.height, Instant::now(), reduce);
                // Grow the backing window once before revealing rows. Keep it
                // until the closing animation finishes, then trim it once.
                let native = f64::from(f32::from(window.viewport_size().height));
                if rect.height > native || (rect.height < native && reveal.height == rect.height) {
                    life.desktop.place(rect, area.scale);
                }
            }
            if window.viewport_size() != window.bounds().size {
                window.bounds_changed(cx);
            }
        })
        .detach();
        cx.on_app_quit(|panel, _| {
            panel.index.shutdown();
            if let Some(life) = panel.lifecycle.take() {
                drop(life._watch);
                drop(life.watch_task);
                // GPUI limits returned quit futures to 200 ms. Drain here
                // before it tears down the window. Only background login
                // work can be pending, never another UI callback.
                gpui_kit::block_on(life.reloads.shutdown());
            }
            panel.session.apply(Event::Quit, Duration::ZERO);
            async {}
        })
        .detach();

        cx.spawn_in(window, async move |panel, cx| {
            while let Ok(cmd) = menu_rx.recv().await {
                if panel
                    .update_in(cx, |panel, window, cx| match cmd.as_str() {
                        "config" => panel.open_config(cx),
                        "licenses" => panel.open_licenses(window, cx),
                        "quit" => cx.quit(),
                        _ => (),
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |panel, cx| {
            while let Ok(key) = rx.recv().await {
                if panel
                    .update_in(cx, |panel, window, cx| {
                        let Some(life) = &panel.lifecycle else { return };
                        if life.binding.is_none_or(|k| native_key(k).id() != key.id) {
                            return;
                        }
                        let event = match key.state {
                            HotKeyState::Pressed => Event::Pressed(life.capture(&panel.session)),
                            HotKeyState::Released => Event::Released,
                        };
                        panel.dispatch(event, window, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn ensure_manual_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(instance) = self
            .lifecycle
            .as_mut()
            .and_then(|life| life._instance.take())
        {
            self.dispatch(Event::Failed(Failure::Shortcut), window, cx);
            // A second launch requests a manual open. Watch the lock only
            // during shortcut failure and keep filesystem work off the UI.
            let mut watcher = instance;
            cx.spawn_in(window, async move |panel, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(300))
                        .await;
                    let result =
                        cx.background_executor()
                            .spawn(async move {
                                poll_manual_open(watcher, Instance::manual_open_requested)
                            })
                            .await;
                    let (guard, requested) = match result {
                        Ok(next) => next,
                        Err(error) => {
                            eprintln!("Cannot monitor manual launches: {error}. Restart Zackig.");
                            let _ = cx.update(|_, cx| cx.quit());
                            break;
                        }
                    };
                    let Ok(Some(guard)) = panel.update_in(cx, |panel, window, cx| {
                        if panel.shortcut_registered() {
                            panel.lifecycle.as_mut().unwrap()._instance = Some(guard);
                            return None;
                        }
                        if requested {
                            panel.manual_open(window, cx);
                        }
                        Some(guard)
                    }) else {
                        break;
                    };
                    watcher = guard;
                }
            })
            .detach();
            cx.defer_in(window, |panel, window, cx| panel.manual_open(window, cx));
        }
    }

    fn expire_at(
        &mut self,
        id: zackig_core::Activation,
        at: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(life) = &mut self.lifecycle else {
            return;
        };
        let start = life.start;
        if start.elapsed() >= at {
            self.dispatch(Event::Expire(id), window, cx);
        } else {
            life.expiry = Some(cx.spawn_in(window, async move |panel, cx| {
                while let Some(delay) = at.checked_sub(start.elapsed()) {
                    cx.background_executor().timer(delay).await;
                }
                let _ = panel.update_in(cx, |panel, window, cx| {
                    panel.dispatch(Event::Expire(id), window, cx);
                });
            }));
        }
    }

    pub(crate) fn manual_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(life) = &self.lifecycle else { return };
        let target = life.capture(&self.session);
        self.dispatch(Event::Open(target), window, cx);
    }

    pub(crate) fn dispatch(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let Some(life) = &mut self.lifecycle else {
            return;
        };
        // Escape or the shortcut may race a native focus change. Check
        // before hiding, then let the adapter re-check at restoration.
        let may_restore = matches!(
            event,
            Event::Escape | Event::Pressed(_) | Event::Completed { restore: true }
        ) && life.desktop.key();
        let prior = match event {
            Event::Pressed(target) | Event::Open(target) => target,
            _ => None,
        };
        let effects = apply_session(
            &mut self.session,
            event,
            life.start.elapsed(),
            cfg!(windows),
        );
        if effects
            .iter()
            .any(|e| matches!(e, Effect::Show(_) | Effect::Hide))
        {
            self.cancel_action(matches!(event, Event::Blur(_)));
            if self.session.active().is_none() {
                self.dismiss_results();
            } else if !effects.contains(&Effect::SyncQuery) {
                self.refresh_results();
            }
        }
        if matches!(event, Event::Failed(Failure::Hide)) && self.session.active().is_some() {
            self.refresh_results();
        }
        for effect in effects {
            let rows = self.layout_rows();
            let Some(life) = &mut self.lifecycle else {
                break;
            };
            let result = match effect {
                Effect::SyncQuery => {
                    self.sync_query(window, cx);
                    Ok(())
                }
                Effect::SelectAll => {
                    self.input
                        .update(cx, |field, cx| field.select_all(window, cx));
                    Ok(())
                }
                Effect::ExpireAt(id, at) => {
                    self.expire_at(id, at, window, cx);
                    Ok(())
                }
                Effect::Show(id) => {
                    life.expiry = None;
                    life.area = Some(life.desktop.work_area(self.display, prior));
                    if !life.place(rows) {
                        self.dispatch(Event::Failed(Failure::Show(id)), window, cx);
                        break;
                    }
                    #[cfg(target_os = "macos")]
                    {
                        let height = zackig_core::layout(life.area.unwrap(), rows).height;
                        life.reveal = Some(Reveal::new(height, Instant::now()));
                        life.desktop.layout_glass(height);
                    }
                    if let Some(licenses) = &self.licenses {
                        licenses.focus.focus(window, cx);
                    } else {
                        self.input.update(cx, |field, cx| field.focus(window, cx));
                    }
                    life.activation =
                        Some(cx.observe_window_activation(window, move |panel, w, cx| {
                            if !w.is_window_active()
                                && panel.lifecycle.as_ref().is_some_and(|l| !l.desktop.key())
                            {
                                panel.dispatch(Event::Blur(id), w, cx);
                            }
                        }));
                    life.desktop.show(id)
                }
                Effect::Hide => {
                    let result = finish_hide(&mut life.activation, life.desktop.hide());
                    if result.is_ok() {
                        life.area = None;
                        self.licenses = None;
                    }
                    result
                }
                Effect::Restore(target) if may_restore => life.desktop.restore(target),
                Effect::Restore(_) => Ok(()),
            };
            if let Err(failure) = result {
                eprintln!("Desktop operation failed: {failure:?}");
                self.dispatch(Event::Failed(failure), window, cx);
                break;
            }
        }
        cx.notify();
    }
}

impl Panel {
    #[cfg(target_os = "macos")]
    pub(crate) fn reveal_surface(&self, window: &Window) -> Option<(gpui_kit::Pixels, bool)> {
        let life = self.lifecycle.as_ref()?;
        life.area?;
        let reveal = life.reveal.as_ref()?;
        if reveal.height != reveal.target {
            window.request_animation_frame();
        }
        let glass = life.desktop.layout_glass(reveal.height);
        Some((px(reveal.height as f32), glass))
    }

    #[cfg(windows)]
    pub(crate) fn resize_results(&self) {
        if let Some(life) = &self.lifecycle
            && life.area.is_some()
            && !life.place(self.layout_rows())
        {
            eprintln!("Cannot resize launcher");
        }
    }
}

impl Lifecycle {
    fn place(&self, count: usize) -> bool {
        self.area.is_some_and(|area| {
            self.desktop
                .place(zackig_core::layout(area, count), area.scale)
        })
    }

    fn capture(&self, session: &zackig_core::Session) -> Option<zackig_core::TargetId> {
        if session.active().is_some() {
            None
        } else {
            self.desktop.foreground()
        }
    }
}

fn apply_session(
    session: &mut zackig_core::Session,
    event: Event,
    now: Duration,
    native_no_repeat: bool,
) -> Vec<Effect> {
    // HotKey::new registers MOD_NOREPEAT on Windows. Each WM_HOTKEY
    // starts a distinct press, even if global-hotkey's release poll for
    // the previous press has not fired. macOS still needs the session latch.
    if native_no_repeat && matches!(event, Event::Pressed(_)) {
        session.apply(Event::Released, now);
    }
    session.apply(event, now)
}

fn poll_manual_open(
    mut guard: Instance,
    poll: impl FnOnce(&mut Instance) -> io::Result<bool>,
) -> io::Result<(Instance, bool)> {
    let requested = poll(&mut guard)?;
    Ok((guard, requested))
}

fn finish_hide(
    activation: &mut Option<Subscription>,
    result: Result<(), Failure>,
) -> Result<(), Failure> {
    result?;
    *activation = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn reveal_reverses_from_visible_height_and_respects_reduced_motion() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut reveal = Reveal::new(64., start);
        reveal.advance(495., start, false);
        assert_eq!(reveal.height, 64.);
        reveal.advance(495., at(50), false);
        let partial = reveal.height;
        assert!(partial > 64. && partial < 495.);
        reveal.advance(64., at(55), false);
        assert_eq!(reveal.height, partial);
        reveal.advance(64., at(90), false);
        assert!(reveal.height > 64. && reveal.height < partial);
        reveal.advance(64., at(210), false);
        assert_eq!(reveal.height, 64.);
        reveal.advance(131., at(220), true);
        assert_eq!(reveal.height, 131.);
    }

    #[test]
    fn shortcut_press_before_delayed_release() {
        assert!(!native_key(zackig_core::Config::default().hotkey).repeat);
        for native_no_repeat in [false, true] {
            let mut session = zackig_core::Session::default();
            let press = Event::Pressed(None);
            let mut apply =
                |event| apply_session(&mut session, event, Duration::ZERO, native_no_repeat);
            assert!(matches!(apply(press).as_slice(), [Effect::Show(_)]));
            apply(Event::Escape);
            let reopen = apply(press);
            assert_eq!(
                matches!(reopen.as_slice(), [Effect::Show(_)]),
                native_no_repeat
            );
            assert!(apply(Event::Released).is_empty());
            if !native_no_repeat {
                assert!(matches!(apply(press).as_slice(), [Effect::Show(_)]));
                assert!(apply(press).is_empty());
            } else {
                assert!(apply(press).contains(&Effect::Hide));
            }
        }
    }

    #[test]
    fn failed_poll_reports_error_and_releases_instance() {
        let dir = tempfile::tempdir().unwrap();
        let guard = Instance::acquire(dir.path()).unwrap().unwrap();
        let result = poll_manual_open(guard, |_| Err(io::ErrorKind::PermissionDenied.into()));
        assert!(Instance::acquire(dir.path()).unwrap().is_some());
        assert_eq!(
            result.err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn failed_hide_keeps_blur_observer_until_native_hide_succeeds() {
        let mut observer = Some(Subscription::new(|| {}));
        assert_eq!(
            finish_hide(&mut observer, Err(Failure::Hide)),
            Err(Failure::Hide)
        );
        assert!(observer.is_some());
        finish_hide(&mut observer, Ok(())).unwrap();
        assert!(observer.is_none());
    }
}
