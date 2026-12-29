use gpui_kit::{
    App,
    component::{ActiveTheme, Icon},
    div,
    prelude::*,
    px,
};
use zackig_core::ROW_HEIGHT;

#[derive(Clone, Copy)]
pub(crate) struct Row(&'static str, &'static str);

pub(crate) fn fixtures(query: &str) -> Vec<Row> {
    const APPS: &[Row] = &[
        Row("Visual Studio Code", "icons/square-terminal.svg"),
        Row("Vivaldi", "icons/globe.svg"),
        Row("Vim", "icons/file-text.svg"),
        Row("VLC", "icons/play.svg"),
        Row("Videos", "icons/gallery-vertical-end.svg"),
        Row("Voice Recorder", "icons/mic.svg"),
        Row("Virtual Machines", "icons/cpu.svg"),
        Row("Viewer", "icons/eye.svg"),
        Row("Version Control", "icons/github.svg"),
        Row("Vector Editor", "icons/palette.svg"),
        Row("Volume Manager", "icons/hard-drive.svg"),
        Row("VPN", "icons/network.svg"),
        Row("Calendar", "icons/calendar.svg"),
        Row("Settings", "icons/settings.svg"),
    ];
    let query = query.trim();
    if query.is_empty() || query.len() > 32 {
        return Vec::new();
    }
    APPS.iter()
        .copied()
        .filter(|row| {
            row.0
                .get(..query.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(query))
        })
        .collect()
}

impl Row {
    pub fn render(self, selected: bool, cx: &App) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .rounded_md()
            .h(px(ROW_HEIGHT as f32))
            .flex_shrink_0()
            .child(Icon::default().path(self.1))
            .child(div().flex_1().truncate().child(self.0))
            .when(selected, |row| {
                row.bg(cx.theme().primary)
                    .text_color(cx.theme().primary_foreground)
                    .child(div().text_sm().child("Open ↵"))
            })
    }
}
