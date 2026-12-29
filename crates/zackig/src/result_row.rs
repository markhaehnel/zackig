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
    use zackig_calc::{CalcError, Number, Value};
    let (symbol, text) = match row {
        Row::App(app) => ("", app.name.clone()),
        Row::Calculation(Value::Scalar(Number::Exact(n))) => ("=", n.to_string()),
        Row::Calculation(Value::Scalar(Number::Approx(n))) => ("≈", n.to_string()),
        Row::Calculation(Value::Quantity(q)) => {
            let unit = q.unit.symbol();
            match &q.magnitude {
                Number::Exact(n) => ("=", format!("{n} {unit}")),
                Number::Approx(n) => ("≈", format!("{n} {unit}")),
            }
        }
        Row::Calculation(Value::Clock(clock)) => ("=", clock.to_string()),
        Row::Calculation(Value::Date(date)) => ("=", date.to_string()),
        Row::Calculation(Value::Zoned(zoned)) => (
            "=",
            format!(
                "{} {} {} {}",
                zackig_calc::Clock {
                    time: zoned.time(),
                    day_offset: 0
                },
                zoned.date(),
                zoned.time_zone().iana_name().unwrap_or(""),
                zoned.offset()
            ),
        ),
        Row::Calculation(Value::Duration(duration)) => {
            let sign = if duration.is_negative() { "−" } else { "" };
            ("=", format!("{sign}{:#}", duration.abs()))
        }
        Row::Error(error) => (
            "!",
            match error {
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
        .when(selected, |view| {
            view.bg(cx.theme().primary)
                .text_color(cx.theme().primary_foreground)
                .when_some(modifiers.and_then(|m| action(row, m)), |view, op| {
                    view.child(div().text_sm().child(op.label()))
                })
        })
}
