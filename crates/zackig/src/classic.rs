use gpui_kit::{Hsla, rgb, rgba};

/// Palette for the Classic launcher. The dark values come from the approved mockup.
pub(crate) struct Classic {
    pub panel: Hsla,
    pub border: Hsla,
    pub divider: Hsla,
    pub text: Hsla,
    pub selected: Hsla,
}

impl Classic {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                panel: rgba(0x191b22f7).into(),
                border: rgba(0xffffff36).into(),
                divider: rgba(0xffffff1c).into(),
                text: rgb(0xf5f6fa).into(),
                selected: rgb(0x366cce).into(),
            }
        } else {
            Self {
                panel: rgba(0xfafbfef7).into(),
                border: rgba(0x21283844).into(),
                divider: rgba(0x21283824).into(),
                text: rgb(0x191b22).into(),
                selected: rgb(0x366cce).into(),
            }
        }
    }
}
