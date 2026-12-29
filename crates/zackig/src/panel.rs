use gpui_kit::{
    Entity, SharedString, Window,
    component::input::{Input, InputEvent, InputState},
    div,
    prelude::*,
    px,
};

pub struct Panel {
    input: Entity<InputState>,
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
            input,
            query: SharedString::default(),
        }
    }

    pub fn query(&self) -> String {
        self.query.to_string()
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .px(px(12.))
            .child(Input::new(&self.input))
    }
}
