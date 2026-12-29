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
    formats: Option<&zackig_calc::Formats>,
    modifiers: Option<Modifiers>,
    selected: bool,
    icon: Option<std::sync::Arc<gpui_kit::RenderImage>>,
    cx: &App,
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
            None if !symbol.is_empty() => div().w(px(20.)).child(symbol).into_any_element(),
            None => Icon::default()
                .path("icons/square-terminal.svg")
                .into_any_element(),
        })
        .child(div().flex_1().truncate().child(text))
        .when(matches!(row, Row::Calculation(_)), |view| {
            view.when_some(formats.and_then(|f| f.rate_hint.clone()), |view, hint| {
                view.child(div().text_sm().child(hint))
            })
        })
        .when(selected, |view| {
            view.bg(cx.theme().primary)
                .text_color(cx.theme().primary_foreground)
                .when_some(
                    modifiers.and_then(|m| {
                        action(row, m).map(|op| op.label()).or_else(|| {
                            zackig_core::CopyMode::for_row(row, m).map(|mode| mode.label())
                        })
                    }),
                    |view, label| view.child(div().text_sm().child(label)),
                )
        })
}
