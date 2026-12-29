use gpui_kit::{
    Entity, Window,
    component::input::{Input, InputEvent, InputState},
    div,
    prelude::*,
    px,
};

use zackig_core::{Direction, Session};

pub struct Panel {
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
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |field, cx| field.focus(window, cx));
        Self {
            lifecycle: None,
            input,
            session: Session::default(),
        }
    }

    pub(crate) fn sync_query(&self, window: &mut Window, cx: &mut Context<Self>) {
        // set_value resets undo and suppresses Change, preserving the history cursor.
        self.input
            .update(cx, |field, cx| field.set_value(self.query(), window, cx));
        cx.notify();
    }

    pub fn query(&self) -> String {
        self.session.query().to_owned()
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                            if !panel.session.navigate(direction) {
                                return;
                            }
                            panel.sync_query(window, cx);
                        }
                        "escape" => panel.dispatch(zackig_core::Event::Escape, window, cx),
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
            .flex_col()
            .when(
                self.lifecycle.is_some() && !self.shortcut_registered(),
                |view| view.child("Shortcut unavailable. Launch Zackig again to reopen."),
            )
            .flex()
            .justify_center()
            .px(px(12.))
            .child(Input::new(&self.input))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_kit::base::Root;
    use std::time::Duration;
    use zackig_core::Event;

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
