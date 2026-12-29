use crate::Panel;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, Context, Entity, Subscription, Task, Window,
    WindowBounds, WindowOptions, px, size,
};
use std::{
    io,
    time::{Duration, Instant},
};
use zackig_core::{Effect, Event, Failure};
use zackig_platform::{Desktop, Instance, NativeDesktop};

pub fn start(
    cx: &mut App,
    instance: Instance,
    shortcut: HotKey,
) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Panel>)>> {
    #[cfg(target_os = "macos")]
    cx.set_activation_policy(gpui_kit::ActivationPolicy::Accessory);
    let bounds = Bounds::centered(None, size(px(600.), px(72.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        is_movable: false,
        is_minimizable: false,
        #[cfg(windows)]
        kind: gpui_kit::WindowKind::PopUp,
        is_resizable: false,
        show: false,
        focus: false,
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| {
            let mut panel = Panel::new(window, cx);
            panel.install(instance, shortcut, window, cx);
            panel
        })
    })
}

struct Binding(GlobalHotKeyManager, HotKey);

impl Binding {
    fn register(
        key: HotKey,
        tx: async_channel::Sender<HotKeyState>,
    ) -> global_hotkey::Result<Self> {
        let manager = GlobalHotKeyManager::new()?;
        manager.register(key)?;
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.id == key.id() {
                let _ = tx.try_send(event.state);
            }
        }));
        Ok(Self(manager, key))
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        if let Err(e) = self.0.unregister(self.1) {
            eprintln!("Cannot unregister shortcut: {e}");
        }
    }
}

pub(crate) struct Lifecycle {
    expiry: Option<Task<()>>,
    start: Instant,
    desktop: NativeDesktop,
    area: Option<zackig_core::WorkArea>,
    binding: Option<Binding>,
    activation: Option<Subscription>,
}

impl Panel {
    pub fn shortcut_registered(&self) -> bool {
        self.lifecycle.as_ref().is_some_and(|l| l.binding.is_some())
    }

    fn install(
        &mut self,
        instance: Instance,
        key: HotKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (tx, rx) = async_channel::unbounded();
        let binding = Binding::register(key, tx)
            .map_err(|e| eprintln!("Shortcut unavailable: {e}"))
            .ok();
        self.lifecycle = Some(Lifecycle {
            expiry: None,
            start: Instant::now(),
            desktop: NativeDesktop::new(window).expect("Expected a native GPUI window"),
            binding,
            area: None,
            activation: None,
        });
        cx.on_app_quit(|panel, _| {
            panel.lifecycle.take();
            panel.session.apply(Event::Quit, Duration::ZERO);
            async {}
        })
        .detach();

        if self.shortcut_registered() {
            cx.spawn_in(window, async move |panel, cx| {
                let _guard = instance;
                while let Ok(state) = rx.recv().await {
                    if panel
                        .update_in(cx, |panel, window, cx| {
                            let Some(life) = &panel.lifecycle else { return };
                            let event = match state {
                                HotKeyState::Pressed => {
                                    Event::Pressed(life.capture(&panel.session))
                                }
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
        } else {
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
                    watcher = guard;
                    if requested
                        && panel
                            .update_in(cx, |panel, window, cx| {
                                panel.manual_open(window, cx);
                            })
                            .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
            cx.defer_in(window, |panel, window, cx| panel.manual_open(window, cx));
        }
    }

    fn manual_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(life) = &self.lifecycle else { return };
        let target = life.capture(&self.session);
        self.dispatch(Event::Open(target), window, cx);
        #[cfg(target_os = "macos")]
        cx.activate(true);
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
        let effects = self.session.apply(event, life.start.elapsed());
        for effect in effects {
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
                    Ok(())
                }
                Effect::Show(id) => {
                    life.expiry = None;
                    life.area = Some(life.desktop.work_area(self.display, prior));
                    if !life.place(self.rows.len()) {
                        self.dispatch(Event::Failed(Failure::Show(id)), window, cx);
                        break;
                    }
                    self.input.update(cx, |field, cx| field.focus(window, cx));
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
    pub(crate) fn resize_results(&self) {
        if let Some(life) = &self.lifecycle
            && life.area.is_some()
            && !life.place(self.rows.len())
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
