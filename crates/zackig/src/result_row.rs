use gpui_kit::{
    App,
    component::{ActiveTheme, Icon},
    div,
    prelude::*,
    px,
};
use zackig_core::{Modifiers, ROW_HEIGHT, Row, action};

pub(crate) fn render(
    row: &Row,
    modifiers: Option<Modifiers>,
    selected: bool,
    icon: Option<std::sync::Arc<gpui_kit::RenderImage>>,
    cx: &App,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .rounded_md()
        .h(px(ROW_HEIGHT as f32))
        .flex_shrink_0()
        .child(match icon {
            Some(image) => gpui_kit::img(image).size(px(20.)).into_any_element(),
            None => Icon::default()
                .path("icons/square-terminal.svg")
                .into_any_element(),
        })
        .child(div().flex_1().truncate().child(row.app().name.clone()))
        .when(selected, |view| {
            view.bg(cx.theme().primary)
                .text_color(cx.theme().primary_foreground)
                .when_some(modifiers.and_then(|m| action(row, m)), |view, op| {
                    view.child(div().text_sm().child(op.label()))
                })
        })
}
