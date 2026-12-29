use gpui_kit::{
    Entity, ScrollHandle, Window,
    component::input::{Input, InputEvent, InputState},
    component::{ActiveTheme, Theme, ThemeMode},
    div,
    prelude::*,
    px,
};

use crate::result_row::Row;
use std::time::{SystemTime, UNIX_EPOCH};
use zackig_core::{Catalog, Config, Direction, Display, FIELD_HEIGHT, Session};

pub struct Panel {
    pub(crate) display: Display,
    theme: Option<ThemeMode>,
    pub(crate) rows: Vec<Row>,
    pub(crate) index: crate::Index,
    pub(crate) discover: bool,
    pub(crate) monitor: Option<crate::index::Monitor>,
    selected: usize,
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
            selected: 0,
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
        self.index.search.configure(config);
        self.refresh_results();
        cx.notify();
        self.theme = theme;
        match theme {
            Some(mode) => Theme::change(mode, Some(window), cx),
            None => Theme::sync_system_appearance(Some(window), cx),
        }
    }

    pub fn set_catalog(&mut self, catalog: Catalog, cx: &mut Context<Self>) {
        self.index.search.replace_catalog(catalog);
        self.refresh_results();
        cx.notify();
    }

    pub(crate) fn refresh_catalog(&mut self) {
        let previous = self.rows.get(self.selected).map(|row| row.0.id.clone());
        self.refresh_results();
        if let Some(id) = previous
            && let Some(i) = self.rows.iter().position(|row| row.0.id == id)
        {
            self.selected = i;
            self.scroll.scroll_to_item(i);
        }
    }

    fn refresh_results(&mut self) {
        let old = self.rows.len();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        self.rows = self
            .index
            .search
            .rank(self.session.query(), now)
            .into_iter()
            .filter_map(|id| self.index.search.get(&id).cloned().map(Row))
            .collect();
        self.selected = 0;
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

    pub fn query(&self) -> String {
        self.session.query().to_owned()
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.load_icons(self.scroll.top_item(), cx);
        div()
            .capture_key_down(
                cx.listener(|panel, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if panel.session.active().is_none() {
                        return;
                    }
                    let mods = &event.keystroke.modifiers;
                    match event.keystroke.key.as_str() {
                        "up" | "down" if !mods.modified() => {
                            let direction = if event.keystroke.key == "up" {
                                Direction::Up
                            } else {
                                Direction::Down
                            };
                            if panel.session.navigate(direction) {
                                panel.sync_query(window, cx);
                            } else if !panel.rows.is_empty() {
                                panel.selected = match direction {
                                    Direction::Up => panel.selected.saturating_sub(1),
                                    Direction::Down => {
                                        (panel.selected + 1).min(panel.rows.len() - 1)
                                    }
                                };
                                panel.scroll.scroll_to_item(panel.selected);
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
                            row.render(i == self.selected, self.index.icon(&row.0.id), cx)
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
            assert_eq!(panel.selected, 9);
            assert_eq!(panel.query(), "v");
        });
        cx.simulate_input("i");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.rows.len(), 10);
            assert_eq!(panel.selected, 0);
        });
        cx.simulate_input("m");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.rows[0].0.name, "Vim");
            assert_eq!(panel.rows[1].0.name, "Virtual Machines");
        });
        cx.simulate_keystrokes("backspace backspace s");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.rows[0].0.name, "Visual Studio");
            assert_eq!(panel.rows[1].0.name, "Visual Studio Code");
        });
        cx.simulate_input("c");
        panel.read_with(cx, |panel, _| {
            assert_eq!(panel.selected, 0);
            assert_eq!(panel.rows.len(), 2);
            assert_eq!(panel.rows[1].0.name, "Version Control");
            assert_eq!(panel.rows[0].0.name, "Visual Studio Code");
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
