use crate::{Panel, panel_style::PanelStyle};
use gpui_kit::{
    AnyElement, App, FocusHandle, FontWeight, ListAlignment, ListState,
    component::{
        Sizable,
        button::{Button, ButtonVariants},
    },
    div, list,
    prelude::*,
    px,
};
use std::rc::Rc;

const ZACKIG: &str = concat!(
    "Copyright © 2026 Mark Hähnel\n\n",
    "Zackig comes without warranty. You may redistribute it under the GNU General Public License, version 3 only.\n\n",
    include_str!("../../../LICENSE"),
);
const THIRD_PARTY: &str = include_str!("../assets/third-party-licenses.txt");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Document {
    Zackig,
    ThirdParty,
}

impl Document {
    fn paragraphs(self) -> Rc<[&'static str]> {
        let text = match self {
            Self::Zackig => ZACKIG,
            Self::ThirdParty => THIRD_PARTY,
        };
        text.split("\n\n")
            .map(str::trim)
            .filter(|paragraph| !paragraph.is_empty())
            .collect()
    }
}

pub(crate) struct Licenses {
    pub(crate) focus: FocusHandle,
    doc: Document,
    paragraphs: Rc<[&'static str]>,
    scroll: ListState,
}

impl Licenses {
    pub(crate) fn new(cx: &App) -> Self {
        let doc = Document::Zackig;
        let paragraphs = doc.paragraphs();
        Self {
            focus: cx.focus_handle(),
            doc,
            scroll: ListState::new(paragraphs.len(), ListAlignment::Top, px(240.)),
            paragraphs,
        }
    }

    fn select(&mut self, doc: Document) {
        if self.doc != doc {
            self.doc = doc;
            self.paragraphs = doc.paragraphs();
            self.scroll.reset(self.paragraphs.len());
        }
    }

    pub(crate) fn render(&self, style: &PanelStyle, cx: &mut Context<Panel>) -> AnyElement {
        let paragraphs = self.paragraphs.clone();
        let scroll = self.scroll.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .capture_key_down(
                cx.listener(move |panel, event: &gpui_kit::KeyDownEvent, w, cx| {
                    let keys = &event.keystroke;
                    if keys.key == "q"
                        && (cfg!(target_os = "macos") && keys.modifiers.platform
                            || cfg!(windows) && keys.modifiers.control)
                    {
                        cx.quit();
                    } else if keys.modifiers.modified() {
                        return;
                    } else {
                        let page = w.viewport_size().height - px(64.);
                        match keys.key.as_str() {
                            "escape" => panel.close_licenses(w, cx),
                            "up" => scroll.scroll_by(-px(22.)),
                            "down" => scroll.scroll_by(px(22.)),
                            "pageup" => scroll.scroll_by(-page),
                            "pagedown" => scroll.scroll_by(page),
                            _ => return,
                        }
                    }
                    cx.notify();
                    w.prevent_default();
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(8.))
                    .h(px(56.))
                    .px(px(18.))
                    .border_b_1()
                    .border_color(style.divider)
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Licenses"),
                    )
                    .children(
                        [
                            ("zackig-license", "Zackig", Document::Zackig),
                            ("third-party-licenses", "Third party", Document::ThirdParty),
                        ]
                        .into_iter()
                        .map(|(id, label, doc)| {
                            let button = Button::new(id).small().label(label);
                            let button = if self.doc == doc {
                                button
                            } else {
                                button.ghost()
                            };
                            button.on_click(cx.listener(move |panel, _, _, cx| {
                                if let Some(licenses) = &mut panel.licenses {
                                    licenses.select(doc);
                                    cx.notify();
                                }
                            }))
                        }),
                    )
                    .child(
                        Button::new("back-to-search")
                            .small()
                            .ghost()
                            .label("Back to search")
                            .on_click(cx.listener(|panel, _, w, cx| panel.close_licenses(w, cx))),
                    ),
            )
            .child(
                list(self.scroll.clone(), move |index, _, _| {
                    div()
                        .px(px(20.))
                        .pt(px(12.))
                        .text_sm()
                        .line_height(px(19.))
                        .child(paragraphs[index])
                        .into_any_element()
                })
                .flex_1()
                .min_h_0(),
            )
            .into_any_element()
    }
}
