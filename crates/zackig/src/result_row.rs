use gpui_kit::{
    App,
    component::{ActiveTheme, Icon},
    div,
    prelude::*,
    px,
};
use zackig_core::ROW_HEIGHT;

pub(crate) struct Row(pub(crate) zackig_core::AppEntry);

impl Row {
    pub fn render(&self, selected: bool, cx: &App) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .rounded_md()
            .h(px(ROW_HEIGHT as f32))
            .flex_shrink_0()
            .child(Icon::default().path("icons/square-terminal.svg"))
            .child(div().flex_1().truncate().child(self.0.name.clone()))
            .when(selected, |row| {
                row.bg(cx.theme().primary)
                    .text_color(cx.theme().primary_foreground)
                    .child(div().text_sm().child("Open ↵"))
            })
    }
}
