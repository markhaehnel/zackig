use crate::Panel;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, Context, Entity, Subscription, Task, Window,
    WindowBounds, WindowOptions, px, size,
};
use std::time::{Duration, Instant};
use zackig_core::{Effect, Event, Failure, Session};
use zackig_platform::{Desktop, Instance, NativeDesktop};

pub fn start(
    cx: &mut App,
    instance: Instance,
    shortcut: HotKey,
) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Panel>)>> {
    let bounds = Bounds::centered(None, size(px(600.), px(72.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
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
    session: Session,
    start: Instant,
    desktop: NativeDesktop,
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
            session: Session::default(),
            start: Instant::now(),
            desktop: NativeDesktop::new(window).expect("Expected a native GPUI window"),
            binding,
            activation: None,
        });
        cx.on_app_quit(|panel, _| {
            panel.lifecycle.take();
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
                                HotKeyState::Pressed => Event::Pressed(life.capture()),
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
                    let (guard, requested) = cx
                        .background_executor()
                        .spawn(async move {
                            let requested = watcher.manual_open_requested();
                            (watcher, requested)
                        })
                        .await;
                    watcher = guard;
                    if requested.unwrap_or(false)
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
        let target = life.capture();
        self.dispatch(Event::Open(target), window, cx);
        cx.activate(true);
    }

    pub(crate) fn dispatch(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let Some(life) = &mut self.lifecycle else {
            return;
        };
        // Escape or the shortcut may race a native focus change. Check
        // before hiding, then let the adapter re-check at restoration.
        let may_restore = matches!(event, Event::Escape | Event::Pressed(_)) && life.desktop.key();
        for effect in life.session.apply(event, life.start.elapsed()) {
            let result = match effect {
                Effect::Show(id) => {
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
                    life.activation = None;
                    life.desktop.hide()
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

impl Lifecycle {
    fn capture(&self) -> Option<zackig_core::TargetId> {
        if self.session.active().is_some() {
            None
        } else {
            self.desktop.foreground()
        }
    }
}
