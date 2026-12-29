use std::time::Duration;
use zackig_calc::{CalcError, FormatOptions, Formats, Outcome, evaluate, format_value};
use zackig_core::{ActionError, CopyMode, Effect, Event, Modifiers, Row, Session, TargetId};
use zackig_platform::ClipboardError;

fn formatted(input: &str, locale: &str) -> Formats {
    let Outcome::Value(value) = evaluate(input, &Default::default()) else {
        panic!("{input}")
    };
    format_value(&value, &FormatOptions::new("de-DE", locale, 10))
}

fn plain(input: &str, locale: &str) -> String {
    formatted(input, locale).plain
}

#[test]
fn copy_modes() {
    assert_eq!(plain("12 inch in mm", "de-DE"), "304,8");
    assert_eq!(formatted("12 inch in mm", "de-DE").formatted, "304,8 mm");
    assert_eq!(plain("12 inch in mm", "en-US"), "304.8");
    assert_eq!(plain("8h 30min", "en-US"), "8.5");
    assert_eq!(plain("90min", "en-US"), "1.5");
    assert_eq!(formatted("90min", "en-US").formatted, "90 min");
    assert_eq!(plain("08:00 to 09:30 in minutes", "en-US"), "90");
    assert_eq!(plain("90min in minutes", "en-US"), "90");
    assert_eq!(plain("08:00 to 17:00 - 30min", "en-US"), "8.5");
    assert_eq!(plain("06:00 - 22:00", "en-US"), "-16");
    assert_eq!(plain("12:10", "de-DE"), "12:10");
    let result = formatted("12345.6 kg", "en-US");
    assert_eq!(result.display, "12.345,6 kg");
    assert_eq!(result.plain, "12345.6");
    assert_eq!(result.formatted, "12,345.6 kg");
}

#[test]
fn copy_modes_precision_and_budget() {
    assert_eq!(plain("2^64+1", "en-US"), "18446744073709551617");
    assert_eq!(plain("sqrt(2)", "en-US"), "1.414213562");
    assert!(formatted("sqrt(2)", "en-US").approximate);
    assert!(formatted("1/3", "en-US").approximate);
    assert!(!formatted("1/8", "en-US").approximate);
    assert_eq!(plain("2/3", "en-US"), "0.6666666667");
    assert_eq!(plain("10^4095", "en-US").len(), 4096);
    assert_eq!(
        evaluate("10^-4096", &Default::default()),
        Outcome::Invalid(CalcError::Limit)
    );
}

#[test]
fn copy_modes_transfer() {
    let mut session = Session::default();
    let now = Duration::ZERO;
    session.apply(Event::Open(Some(TargetId(1))), now);
    let input = "12 inch in mm";
    session.edit(input.into());
    let Outcome::Value(value) = evaluate(input, &Default::default()) else {
        panic!()
    };
    let row = Row::Calculation(value);
    let formats = formatted(input, "de-DE");
    let plain = CopyMode::for_row(&row, Modifiers::default()).unwrap();
    assert_eq!(plain.label(), "Copy ↵");
    assert!(
        CopyMode::for_row(
            &row,
            Modifiers {
                primary: true,
                shift: false
            }
        )
        .is_none()
    );
    assert!(matches!(
        plain.transfer(&formats, |text| {
            assert_eq!(text, "304,8");
            Err(ClipboardError)
        }),
        Err(ActionError::Clipboard)
    ));
    assert_eq!(session.query(), input);
    assert!(session.active().is_some());
    let shift = CopyMode::for_row(
        &row,
        Modifiers {
            shift: true,
            primary: false,
        },
    )
    .unwrap();
    assert_eq!(shift.label(), "Copy Formatted ↵");
    let event = shift
        .transfer(&formats, |text| {
            assert_eq!(text, "304,8 mm");
            Ok::<_, ClipboardError>(())
        })
        .unwrap();
    assert_eq!(
        session.apply(event, now),
        [
            Effect::SyncQuery,
            Effect::Hide,
            Effect::Restore(TargetId(1))
        ]
    );
    assert_eq!(session.query(), "");
}
