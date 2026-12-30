use gpui_kit::{Background, Hsla};

pub(crate) struct PanelStyle {
    pub fill: Background,
    pub border: Hsla,
    pub divider: Hsla,
    pub text: Hsla,
    pub selection: Background,
    pub selected_text: Hsla,
    #[cfg(target_os = "macos")]
    pub selection_border: Hsla,
    #[cfg(target_os = "macos")]
    pub secondary: Hsla,
    #[cfg(target_os = "macos")]
    key_fill: Hsla,
}

#[cfg(windows)]
impl PanelStyle {
    pub fn classic(dark: bool) -> Self {
        let classic = crate::classic::Classic::new(dark);
        Self {
            fill: classic.panel.into(),
            border: classic.border,
            divider: classic.divider,
            text: classic.text,
            selection: classic.selected.into(),
            selected_text: gpui_kit::white(),
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) const GLASS_RADIUS: f32 = 26.;

#[cfg(target_os = "macos")]
impl PanelStyle {
    pub fn glass(dark: bool, native: bool) -> Self {
        use gpui_kit::{linear_color_stop, linear_gradient, rgb, rgba};

        let gradient = |start, end| {
            linear_gradient(
                155.,
                linear_color_stop(rgba(start), 0.),
                linear_color_stop(rgba(end), 1.),
            )
        };
        if dark {
            Self {
                fill: if native {
                    gradient(0x1823388c, 0x101828a8)
                } else {
                    gradient(0x252f44ff, 0x151d2eff)
                },
                border: rgba(0xe4f0ff79).into(),
                divider: rgba(0xe3f0ff32).into(),
                text: rgb(0xf8faff).into(),
                selection: gradient(0x9cbcff38, 0x6ea0ff2c),
                selected_text: rgb(0xf8faff).into(),
                selection_border: rgba(0xc4deff5e).into(),
                secondary: rgb(0xd0daec).into(),
                key_fill: rgba(0xe9f4ff19).into(),
            }
        } else {
            Self {
                fill: if native {
                    gradient(0xf6f9ff87, 0xe7eeff9c)
                } else {
                    gradient(0xf6f9ffff, 0xe5edffff)
                },
                border: rgba(0xffffffb5).into(),
                divider: rgba(0x1d386330).into(),
                text: rgb(0x172038).into(),
                selection: gradient(0xf2f7ffae, 0xd5e4ffb5),
                selected_text: rgb(0x172038).into(),
                selection_border: rgba(0xf7fbffcf).into(),
                secondary: rgb(0x354461).into(),
                key_fill: rgba(0xf9fcff60).into(),
            }
        }
    }

    pub fn keycap(&self, label: &'static str) -> gpui_kit::Div {
        use gpui_kit::{Styled, div, prelude::*, px};

        div()
            .flex_shrink_0()
            .min_w(px(25.))
            .px(px(5.))
            .rounded(px(6.))
            .border_1()
            .border_color(self.divider)
            .bg(self.key_fill)
            .text_color(self.secondary)
            .text_size(px(12.))
            .line_height(px(19.))
            .text_center()
            .child(label)
    }
}
