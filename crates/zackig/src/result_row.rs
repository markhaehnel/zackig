use crate::panel_style::PanelStyle;
use gpui_kit::{component::Icon, div, prelude::*, px};
use zackig_core::{Modifiers, ROW_HEIGHT, Row, action};

pub(crate) fn render(
    row: &Row,
    formats: Option<&zackig_calc::Formats>,
    modifiers: Option<Modifiers>,
    selected: bool,
    icon: Option<std::sync::Arc<gpui_kit::RenderImage>>,
    style: &PanelStyle,
) -> impl IntoElement {
    use zackig_calc::CalcError;
    let (symbol, text) = match row {
        Row::App(app) => ("", app.name.clone()),
        Row::Calculation(_) => {
            let result = formats.expect("calculation published with formats");
            (
                if result.approximate { "≈" } else { "=" },
                result.display.clone(),
            )
        }
        Row::Error(error) => (
            "!",
            match error {
                CalcError::RateUnavailable => "Exchange rate unavailable",
                CalcError::Syntax => "Invalid expression",
                CalcError::Grouping => "Invalid digit grouping",
                CalcError::DivisionByZero => "Cannot divide by zero",
                CalcError::Domain => "Outside the valid range",
                CalcError::Dimensions => "Incompatible units",
                CalcError::AmbiguousUnit => "Specify metres or minutes",
                CalcError::AmbiguousTime => "Local time occurs twice",
                CalcError::NonexistentTime => "Local time does not exist",
                CalcError::UnknownCity => "Unknown city or time zone",
                CalcError::Limit => "Calculation limit exceeded",
            }
            .into(),
        ),
    };
    let calculation = matches!(row, Row::Calculation(_));
    let view = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(12.))
        .rounded(px(if cfg!(target_os = "macos") { 13. } else { 9. }))
        .text_size(px(if cfg!(target_os = "macos") { 15. } else { 18. }))
        .h(px(ROW_HEIGHT as f32))
        .flex_shrink_0();
    #[cfg(target_os = "macos")]
    let view = view.border_1().border_color(if selected {
        style.selection_border
    } else {
        gpui_kit::transparent_black()
    });
    view.child(match icon {
        Some(image) => gpui_kit::img(image)
            .size(px(30.))
            .flex_shrink_0()
            .into_any_element(),
        None if !symbol.is_empty() => {
            let symbol = div().flex_shrink_0().child(symbol);
            #[cfg(target_os = "macos")]
            let symbol = symbol.w(px(30.)).text_center().text_size(px(23.));
            symbol.into_any_element()
        }
        None => Icon::default()
            .path("icons/square-terminal.svg")
            .size(px(30.))
            .into_any_element(),
    })
    .child(
        div()
            .flex_1()
            .truncate()
            .when(calculation, |value| {
                value
                    .text_size(px(23.))
                    .font_weight(gpui_kit::FontWeight(550.))
            })
            .child(text),
    )
    .when(calculation, |view| {
        view.when_some(formats.and_then(|f| f.rate_hint.clone()), |view, hint| {
            let hint = div().text_sm().child(hint);
            #[cfg(target_os = "macos")]
            let hint = hint
                .min_w_0()
                .truncate()
                .text_size(px(11.))
                .text_color(style.secondary);
            view.child(hint)
        })
    })
    .when(selected, |view| {
        view.bg(style.selection)
            .text_color(style.selected_text)
            .when_some(
                modifiers.and_then(|m| {
                    action(row, m)
                        .map(|op| op.label())
                        .or_else(|| zackig_core::CopyMode::for_row(row, m).map(|mode| mode.label()))
                }),
                |view, label| view.child(action_hint(label, style)),
            )
    })
}

#[cfg(target_os = "macos")]
fn action_hint(label: &'static str, style: &PanelStyle) -> impl IntoElement {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(style.secondary)
        .whitespace_nowrap()
        .child(label.strip_suffix(" ↵").unwrap_or(label))
        .child(style.keycap("↵"))
}

#[cfg(windows)]
fn action_hint(label: &'static str, _: &PanelStyle) -> impl IntoElement {
    div()
        .text_size(px(15.))
        .opacity(0.8)
        .whitespace_nowrap()
        .child(label)
}
