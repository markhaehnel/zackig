use jiff::{SignedDuration, civil::date};
use zackig_calc::{CalcError, EvalContext, Outcome, Value, evaluate, resolve_city};

fn context(month: i8, day: i8) -> EvalContext {
    EvalContext {
        now: date(2026, month, day)
            .at(12, 0, 0, 0)
            .in_tz("Europe/Berlin")
            .unwrap(),
        ..Default::default()
    }
}

fn calc(input: &str) -> Outcome {
    evaluate(input, &context(3, 15))
}

fn clock(input: &str) -> String {
    let Outcome::Value(Value::Clock(c)) = calc(input) else {
        panic!("{input}: {:?}", calc(input))
    };
    c.to_string()
}

#[test]
fn time_semantics() {
    assert_eq!(clock("8:00 + 4 hours - 30 m + 40min"), "12:10");
    assert_eq!(clock("23:30 + 2h"), "01:30 (+1 day)");
    assert_eq!(clock("00:00 - 1m"), "23:59 (-1 day)");
    assert_eq!(clock("00:30 + 1.5h"), "02:00");
    for (input, minutes) in [
        ("06:00 - 22:00", -960),
        ("22:00 to 06:00", 480),
        ("08:00 to 08:00", 0),
        ("08:00 to 17:00 - 30min", 510),
        ("08:00 to 17:00 - 10h", -60),
    ] {
        assert_eq!(
            calc(input),
            Outcome::Value(Value::Duration(SignedDuration::from_secs(minutes * 60))),
            "{input}"
        );
    }
    assert_eq!(calc("22:00 to 06:00 in min"), calc("480min"));
    assert_eq!(
        calc("today + 14 days"),
        Outcome::Value(Value::Date(date(2026, 3, 29)))
    );
    assert_eq!(
        evaluate("today + 1 day", &context(10, 25)),
        Outcome::Value(Value::Date(date(2026, 10, 26)))
    );
    assert_eq!(
        calc("today + 1 hour"),
        Outcome::Invalid(CalcError::Dimensions)
    );
}

#[test]
fn zones_and_transitions() {
    assert_eq!(
        resolve_city("Berlin").unwrap().iana_name(),
        Some("Europe/Berlin")
    );
    for input in [
        "14:00 Berlin in New York",
        "14:00 Europe/Berlin in America/New_York",
    ] {
        let Outcome::Value(Value::Zoned(z)) = calc(input) else {
            panic!("{input}")
        };
        assert_eq!(z.datetime(), date(2026, 3, 15).at(9, 0, 0, 0));
        assert_eq!(z.time_zone().iana_name(), Some("America/New_York"));
    }
    let march = context(3, 29);
    assert_eq!(
        evaluate("22:00 Berlin to 06:00 Berlin", &march),
        Outcome::Value(Value::Duration(SignedDuration::from_secs(-16 * 3600)))
    );
    let custom = EvalContext {
        cities: &[("Home", "Europe/Berlin")],
        ..march.clone()
    };
    assert_eq!(
        evaluate("02:30 Home", &custom),
        Outcome::Invalid(CalcError::NonexistentTime)
    );
    assert_eq!(
        evaluate("02:30 Berlin", &march),
        Outcome::Invalid(CalcError::NonexistentTime)
    );
    assert_eq!(
        evaluate("02:30 Berlin", &context(10, 25)),
        Outcome::Invalid(CalcError::AmbiguousTime)
    );
    assert_eq!(
        evaluate("01:30 Berlin + 1h", &march),
        evaluate("03:30 Berlin", &march)
    );
    assert_eq!(
        evaluate("03:30 Berlin - 01:30 Berlin", &march),
        Outcome::Value(Value::Duration(SignedDuration::from_secs(3600)))
    );
    assert_eq!(
        calc("12:30 Berlin in Atlantis"),
        Outcome::Invalid(CalcError::UnknownCity)
    );
}

#[test]
fn incomplete_and_invalid_time_inputs() {
    for input in [
        "8:",
        "08:0",
        "08:00 +",
        "08:00 Berlin in",
        "08:00 Ber",
        "08:00 Berlin i",
        "08:00 Berlin in New",
        "08:00 t",
        "08:00 to 1",
        "08:00 to 17",
        "08:00 Berlin to 17",
        "today + 1",
    ] {
        assert_eq!(calc(input), Outcome::Incomplete, "{input}");
    }
    for input in [
        "24:00",
        "08:00 to 24",
        "03:60",
        "12:00 + 1kg",
        "11:30 + 9999999999999999999999d",
        "today + 99999999999999999 days",
    ] {
        assert!(matches!(calc(input), Outcome::Invalid(_)), "{input}");
    }
    assert_eq!(calc("TodayApp"), Outcome::NoMatch);
}
