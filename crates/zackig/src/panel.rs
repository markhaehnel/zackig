use gpui_kit::{
    Entity, SharedString, Window,
    component::input::{Input, InputEvent, InputState},
    div,
    prelude::*,
    px,
};

pub struct Panel {
    pub(crate) lifecycle: Option<crate::lifecycle::Lifecycle>,
    pub(crate) input: Entity<InputState>,
    query: SharedString,
}

impl Panel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search apps or calculate"));
        cx.subscribe(&input, |panel, field, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                panel.query = field.read(cx).value();
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |field, cx| field.focus(window, cx));
        Self {
            lifecycle: None,
            input,
            query: SharedString::default(),
        }
    }

    pub fn query(&self) -> String {
        self.query.to_string()
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .capture_key_down(
                cx.listener(|panel, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if panel.lifecycle.is_none() {
                        return;
                    }
                    let mods = &event.keystroke.modifiers;
                    match event.keystroke.key.as_str() {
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
