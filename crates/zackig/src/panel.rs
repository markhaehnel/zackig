use gpui_kit::{
    Entity, ScrollHandle, Window,
    component::input::{Input, InputEvent, InputState},
    component::{ActiveTheme, Theme, ThemeMode},
    div,
    prelude::*,
    px,
};

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use zackig_core::{
    ActionError, AppRequest, Catalog, Config, Direction, Display, FIELD_HEIGHT, Modifiers, Row,
    Session, action, direct_index,
};

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn modifiers(m: &gpui_kit::Modifiers) -> Option<Modifiers> {
    let (primary, other) = if cfg!(windows) {
        (m.control, m.platform)
    } else {
        (m.platform, m.control)
    };
    (!m.alt && !other && !m.function).then_some(Modifiers {
        primary,
        shift: m.shift,
    })
}

pub struct Panel {
    pub(crate) display: Display,
    theme: Option<ThemeMode>,
    pub(crate) rows: Vec<Row>,
    pub(crate) index: crate::Index,
    pub(crate) discover: bool,
    pub(crate) monitor: Option<crate::index::Monitor>,
    selected: Option<usize>,
    precise: bool,
    pending: Option<Arc<AtomicBool>>,
    action_error: Option<ActionError>,
    scroll: ScrollHandle,
    pub(crate) lifecycle: Option<crate::lifecycle::Lifecycle>,
    pub(crate) input: Entity<InputState>,
    pub(crate) session: Session,
}

impl Panel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search apps or calculate"));
        cx.subscribe(&input, |panel, field, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                panel.session.edit(field.read(cx).value().to_string());
                panel.refresh_results();
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |field, cx| field.focus(window, cx));
        Theme::sync_system_appearance(Some(window), cx);
        cx.observe_window_appearance(window, |panel, window, cx| {
            if panel.theme.is_none() {
                Theme::sync_system_appearance(Some(window), cx);
            }
        })
        .detach();
        Self {
            display: Display::Primary,
            theme: None,
            rows: Vec::new(),
            index: crate::Index::default(),
            discover: false,
            monitor: None,
            selected: Some(0),
            precise: false,
            pending: None,
            action_error: None,
            scroll: ScrollHandle::new(),
            lifecycle: None,
            input,
            session: Session::default(),
        }
    }

    /// None follows the system. Display changes apply on the next activation.
    pub fn configure_panel(
        &mut self,
        config: &Config,
        theme: Option<ThemeMode>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.display = config.display;
        if self.precise != config.precise_window_control {
            self.pending = None;
        }
        self.precise = config.precise_window_control;
        self.index.search.configure(config);
        self.refresh_catalog();
        cx.notify();
        self.theme = theme;
        match theme {
            Some(mode) => Theme::change(mode, Some(window), cx),
            None => Theme::sync_system_appearance(Some(window), cx),
        }
    }

    pub fn set_catalog(&mut self, catalog: Catalog, cx: &mut Context<Self>) {
        self.index.search.replace_catalog(catalog);
        self.refresh_catalog();
        cx.notify();
    }

    pub(crate) fn refresh_catalog(&mut self) {
        let previous = self
            .selected
            .and_then(|i| self.rows.get(i))
            .map(|row| row.app().id.clone());
        let stale = self.selected.is_none();
        let pending = self.pending.take();
        self.refresh_results();
        if let Some(i) = self
            .rows
            .iter()
            .position(|row| Some(&row.app().id) == previous.as_ref())
        {
            self.selected = Some(i);
            self.pending = pending;
            self.scroll.scroll_to_item(i);
        } else if previous.is_some() || stale {
            // Do not silently substitute another result for the removed row.
            self.selected = None;
            self.action_error = Some(ActionError::Unavailable);
        }
    }

    fn refresh_results(&mut self) {
        self.pending = None;
        self.action_error = None;
        let old = self.rows.len();
        self.rows = self
            .index
            .search
            .rank(self.session.query(), unix_seconds())
            .into_iter()
            .filter_map(|id| self.index.search.get(&id).cloned().map(Row::App))
            .collect();
        self.selected = Some(0);
        self.scroll.scroll_to_item(0);
        if old != self.rows.len() {
            self.resize_results();
        }
    }

    pub(crate) fn sync_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // set_value resets undo and suppresses Change, preserving the history cursor.
        let query = self.query();
        self.input
            .update(cx, |field, cx| field.set_value(query, window, cx));
        self.refresh_results();
        cx.notify();
    }

    fn direct(&self, digit: usize) -> Option<usize> {
        // GPUI's top_item and bottom_item can include a row touching
        // the viewport boundary. Count only fully visible items.
        let bounds = self.scroll.bounds();
        let offset = self.scroll.offset().y;
        let mut visible = (self.scroll.top_item()..=self.scroll.bottom_item())
            .filter(|&i| {
                self.scroll.bounds_for_item(i).is_some_and(|b| {
                    b.top() + offset >= bounds.top() && b.bottom() + offset <= bounds.bottom()
                })
            })
            .take(8);
        let first = visible.next()?;
        direct_index(digit, first..first + 1 + visible.count())
    }

    fn perform(
        &mut self,
        index: usize,
        mods: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending.is_some() {
            return;
        }
        let Some(activation) = self.session.active() else {
            return;
        };
        let Some(row) = self.rows.get(index) else {
            return;
        };
        let Some(op) = action(row, mods) else { return };
        let request = AppRequest::new(&self.index.search, &row.app().id, op);
        let (Ok(request), Some(life)) = (request, self.lifecycle.as_ref()) else {
            self.action_error = Some(ActionError::Unavailable);
            cx.notify();
            return;
        };
        let discovery = life.desktop.discovery.clone();
        let precise = self.precise;
        let token = Arc::new(AtomicBool::new(true));
        let weak = Arc::downgrade(&token);
        self.pending = Some(token);
        self.action_error = None;
        self.selected = Some(index);
        cx.notify();
        cx.spawn_in(window, async move |panel, cx| {
            let worker = weak.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    request.dispatch(|id, op| {
                        discovery.dispatch(id, op, precise, |stage| {
                            // A blur blocks submission. Only an outstanding token
                            // permits post-launch work for the active destination.
                            worker.upgrade().is_some_and(|t| {
                                stage == zackig_platform::DispatchStage::FollowUp
                                    || t.load(Ordering::Acquire)
                            })
                        })
                    })
                })
                .await;
            let _ = panel.update_in(cx, |panel, window, cx| {
                // Editing, cancellation or another activation retires the token.
                if weak.upgrade().is_none() {
                    return;
                }
                panel.pending = None;
                match panel
                    .index
                    .search
                    .record(panel.session.query(), result, unix_seconds())
                {
                    Ok(()) => {
                        panel.dispatch(zackig_core::Event::Launched(activation), window, cx);
                    }
                    Err(error) => panel.action_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn cancel_action(&mut self, blur: bool) {
        if blur {
            // A destination can activate before the launch callback. Prevent
            // queued work but allow an already issued launch to report success.
            if let Some(token) = &self.pending {
                token.store(false, Ordering::Release);
            }
        } else {
            self.pending = None;
        }
    }

    pub fn query(&self) -> String {
        self.session.query().to_owned()
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.load_icons(self.scroll.top_item(), cx);
        let hint = modifiers(&window.modifiers());
        div()
            .on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
            .capture_key_down(
                cx.listener(|panel, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if panel.session.active().is_none() || panel.input.read(cx).is_composing() {
                        return;
                    }
                    let mods = &event.keystroke.modifiers;
                    match event.keystroke.key.as_str() {
                        "enter" if !event.is_held && !event.prefer_character_input => {
                            if let (Some(index), Some(mods)) = (panel.selected, modifiers(mods)) {
                                panel.perform(index, mods, window, cx);
                            }
                        }
                        key if !event.is_held
                            && !event.prefer_character_input
                            && modifiers(mods).is_some_and(|m| m.primary && !m.shift)
                            && key.len() == 1
                            && key.as_bytes()[0].is_ascii_digit() =>
                        {
                            if let Some(index) = panel.direct((key.as_bytes()[0] - b'0') as usize) {
                                panel.perform(index, Modifiers::default(), window, cx);
                            }
                        }
                        "up" | "down" if !mods.modified() => {
                            let direction = if event.keystroke.key == "up" {
                                Direction::Up
                            } else {
                                Direction::Down
                            };
                            if panel.session.navigate(direction) {
                                panel.sync_query(window, cx);
                            } else if !panel.rows.is_empty() {
                                panel.pending = None;
                                panel.action_error = None;
                                let next = match (panel.selected, direction) {
                                    (None, _) => 0,
                                    (Some(i), Direction::Up) => i.saturating_sub(1),
                                    (Some(i), Direction::Down) => (i + 1).min(panel.rows.len() - 1),
                                };
                                panel.selected = Some(next);
                                panel.scroll.scroll_to_item(next);
                                cx.notify();
                            } else {
                                return;
                            }
                        }
                        "escape" => panel.dispatch(zackig_core::Event::Escape, window, cx),
                        "," if (cfg!(target_os = "macos") && mods.platform)
                            || (cfg!(windows) && mods.control) =>
                        {
                            panel.open_config(cx)
                        }
                        "q" if (cfg!(target_os = "macos") && mods.platform)
                            || (cfg!(windows) && mods.control) =>
                        {
                            cx.quit()
                        }
                        _ => return,
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .px(px(12.))
            .child(
                div()
                    .h(px(FIELD_HEIGHT as f32))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .when_some(self.config_error(), |view, error| {
                        let shortcut = if cfg!(windows) { "Ctrl+," } else { "Cmd+," };
                        view.child(div().text_sm().child(format!(
                            "{}:{} {}  Open Config ({shortcut})",
                            error.line, error.column, error.message
                        )))
                    })
                    .when_some(
                        self.action_error.filter(|_| self.config_error().is_none()),
                        |view, error| view.child(div().text_sm().child(error.message())),
                    )
                    .child(Input::new(&self.input)),
            )
            .when(!self.rows.is_empty(), |view| {
                view.child(
                    div()
                        .id("results")
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .children(self.rows.iter().enumerate().map(|(i, row)| {
                            crate::result_row::render(
                                row,
                                hint,
                                Some(i) == self.selected,
                                self.index.icon(&row.app().id),
                                cx,
                            )
                        })),
                )
            })
    }
}

#[cfg(test)]
#[path = "../tests/fixtures/mod.rs"]
mod fixtures;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_kit::base::Root;
    use std::time::Duration;
    use zackig_core::Event;

    #[gpui::test]
    fn classic_results_follow_input_and_selection(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.set_catalog(fixtures::catalog(), cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.update(|window, cx| {
            assert_eq!(cx.theme().mode, ThemeMode::from(window.appearance()));
            for mode in [Some(ThemeMode::Dark), Some(ThemeMode::Light), None] {
                panel.update(cx, |panel, cx| {
                    panel.configure_panel(
                        &Config {
                            display: Display::Cursor,
                            ..Config::default()
                        },
                        mode,
                        window,
                        cx,
                    )
                });
                assert_eq!(
                    cx.theme().mode,
                    mode.unwrap_or_else(|| window.appearance().into())
                );
            }
        });
        panel.read_with(cx, |panel, _| assert!(panel.rows.is_empty()));
        cx.simulate_input("v");
        for _ in 0..9 {
            cx.simulate_keystrokes("down");
        }
        panel.read_with(cx, |panel, _| {
            assert!(panel.rows.len() > 9);
            assert_eq!(panel.selected, Some(9));
            assert_eq!(panel.query(), "v");
        });
        cx.simulate_input("i");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.rows.len(), 10);
            assert_eq!(panel.selected, Some(0));
        });
        cx.simulate_input("m");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.rows[0].app().name, "Vim");
            assert_eq!(panel.rows[1].app().name, "Virtual Machines");
        });
        cx.simulate_keystrokes("backspace backspace s");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.rows[0].app().name, "Visual Studio");
            assert_eq!(panel.rows[1].app().name, "Visual Studio Code");
        });
        cx.simulate_input("c");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, Some(0));
            assert_eq!(panel.rows.len(), 2);
            assert_eq!(panel.rows[1].app().name, "Version Control");
            assert_eq!(panel.rows[0].app().name, "Visual Studio Code");
        });
    }

    #[gpui::test]
    fn stale_target_does_not_redirect_enter_to_a_neighbor(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                panel.set_catalog(fixtures::catalog(), cx);
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        cx.simulate_input("v");
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                let mut config = Config::default();
                config.exclude.push(panel.rows[0].app().name.clone());
                panel.configure_panel(&config, None, window, cx);
                assert!(!panel.rows.is_empty());
                assert_eq!(panel.selected, None);
            });
        });
        cx.simulate_keystrokes("enter");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, None);
            assert_eq!(panel.query(), "v");
            assert_eq!(panel.action_error, Some(ActionError::Unavailable));
        });
        cx.simulate_keystrokes("down");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, Some(0));
            assert_eq!(panel.action_error, None);
        });
    }

    #[gpui::test]
    fn history_updates_the_editor_until_a_real_edit(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut panel = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut panel = Panel::new(window, cx);
                for query in ["first", "second"] {
                    panel.session.apply(Event::Open(None), Duration::ZERO);
                    panel.session.edit(query.into());
                    panel
                        .session
                        .apply(Event::Completed { restore: false }, Duration::ZERO);
                }
                panel.session.apply(Event::Open(None), Duration::ZERO);
                panel
            });
            panel = Some(view.clone());
            Root::new(view, window, cx)
        });
        let panel = panel.unwrap();
        for (key, expected) in [
            ("up", "second"),
            ("up", "first"),
            ("down", "second"),
            ("down", ""),
            ("up", "second"),
        ] {
            cx.simulate_keystrokes(key);
            panel.read_with(cx, |panel, cx| {
                assert_eq!(panel.input.read(cx).value().as_str(), expected)
            });
        }
        cx.simulate_input("!");
        cx.simulate_keystrokes("up");
        panel.read_with(cx, |panel, cx| {
            assert_eq!(panel.input.read(cx).value().as_str(), "second!")
        });
    }
}
