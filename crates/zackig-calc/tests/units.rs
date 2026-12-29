use zackig_calc::{CalcError, EvalContext, Number, Outcome, Quantity, Unit, Value, evaluate};

fn calc(input: &str) -> Outcome {
    evaluate(input, &EvalContext::default())
}

fn quantity(input: &str) -> Quantity {
    let Outcome::Value(Value::Quantity(q)) = calc(input) else {
        panic!("expected quantity for {input}, got {:?}", calc(input))
    };
    q
}

fn converted(input: &str) -> (String, String) {
    let q = quantity(input);
    let Number::Exact(x) = q.magnitude else {
        panic!("expected exact value")
    };
    let decimal: dashu_float::DBig = x.to_float(32).value();
    assert_eq!(dashu_ratio::RBig::try_from(decimal.clone()).unwrap(), x);
    (decimal.to_string(), q.unit.symbol())
}

#[test]
fn unit_dimensions() {
    for (input, value, unit) in [
        ("1/8 inch in mm", "3.175", "mm"),
        ("5ft 11in in cm", "180.34", "cm"),
        ("5ft11in to cm", "180.34", "cm"),
        ("1kg + 250g", "1.25", "kg"),
        ("2.5m * 3m in cm²", "75000", "cm²"),
        ("200°C in F", "392", "°F"),
        ("1.5 GiB in MB", "1610.612736", "MB"),
        ("1 MB to Mb", "8", "Mb"),
        ("3 liters to cm³", "3000", "cm³"),
        ("36 km/h in m/s", "10", "m/s"),
        ("1 km / 2 hours in km/h", "0.5", "km/h"),
        ("1h 30m to min", "90", "min"),
        ("100cm in m", "1", "m"),
        ("-40 °F to Celsius", "-40", "°C"),
        ("0 K in C", "-273.15", "°C"),
        ("1m * 2m", "2", "m²"),
        ("(3 cm)^2 in mm^2", "900", "mm²"),
        ("2kg + 25%", "2.5", "kg"),
        ("10% of 20kg", "2", "kg"),
        ("12 inches in mm / 2", "152.4", "mm"),
        ("-5ft 11in to cm", "-180.34", "cm"),
    ] {
        assert_eq!(converted(input), (value.into(), unit.into()), "{input}");
    }
    assert_eq!(calc("1 kg + 1 m"), Outcome::Invalid(CalcError::Dimensions));
}

#[test]
fn unit_round_trips() {
    for (start, target) in [
        ("3 inches", "cm"),
        ("1°C", "F"),
        ("2 mph", "km/h"),
        ("1lb", "g"),
        ("1GiB", "Mb"),
    ] {
        let q = quantity(start);
        let converted = q.convert(Unit::parse(target).unwrap()).unwrap();
        assert_eq!(converted.convert(q.unit).unwrap(), q);
    }
    assert_eq!(calc("1km / 2m"), calc("500"));
    assert_eq!(calc("1m / 0s"), Outcome::Invalid(CalcError::DivisionByZero));
    assert_eq!(calc("(1cm)^32768"), Outcome::Invalid(CalcError::Limit));
}

#[test]
fn incompatible_units_and_partial_queries() {
    for input in [
        "1m",
        "1kg + 1m",
        "1°C * 2",
        "1K + 2K",
        "-274°C",
        "1°C in kg",
        "2kg + 1",
        "2h 5kg",
        "1m in kg",
        "sin(1kg)",
        "2kg%",
    ] {
        assert!(matches!(calc(input), Outcome::Invalid(_)), "{input}");
    }
    for input in ["1kg in", "1kg to", "1kg in kilog", "1°C in °", "1kg +"] {
        assert_eq!(calc(input), Outcome::Incomplete, "{input}");
    }
    for input in ["1Password", "3D Viewer", "in", "to", "meters"] {
        assert_eq!(calc(input), Outcome::NoMatch, "{input}");
    }
}

#[test]
fn compound_units_resolve_m_from_dimensions() {
    for (input, value, unit) in [
        ("1m / 2s", "0.5", "m/s"),
        ("60 km/h * 2h in m", "120000", "m"),
        ("1m + 30s in s", "90", "s"),
        ("30m * 2 in hours", "1", "h"),
        ("2m * 3m * 4m in L", "24000", "L"),
        ("(3m)^2", "9", "m²"),
        ("1/2h in min", "30", "min"),
        ("1/2°C in F", "32.9", "°F"),
        ("1m² in square centimeters", "10000", "cm²"),
        ("2 cubic metres in l", "2000", "L"),
        ("18 km / h to m / s", "5", "m/s"),
    ] {
        assert_eq!(converted(input), (value.into(), unit.into()), "{input}");
    }
    assert_eq!(calc("1m + 1m"), Outcome::Invalid(CalcError::AmbiguousUnit));
    assert_eq!(calc("1m in kg"), Outcome::Invalid(CalcError::Dimensions));
}

#[test]
fn scaling_alone_does_not_determine_m() {
    for input in ["1/2m", "1m / 2", "3 * 1m"] {
        assert_eq!(
            calc(input),
            Outcome::Invalid(CalcError::AmbiguousUnit),
            "{input}"
        );
    }
    assert_eq!(
        converted("1h + 2 * 15m in min"),
        ("90".into(), "min".into())
    );
    assert_eq!(converted("2h / 2 in m"), ("60".into(), "min".into()));
    assert_eq!(calc("1kg / 2 / 5kg"), calc("0.1"));
}

#[test]
fn mixed_duration_resolves_before_product() {
    assert_eq!(converted("1h + 10% in m"), ("66".into(), "min".into()));
    assert_eq!(calc("1h 30m / 2h"), calc("0.75"));
    assert_eq!(calc("(1h + 30m) / 2h"), calc("0.75"));
    assert_eq!(calc("30m 15s / 1h"), calc("1815/3600"));
    assert_eq!(
        converted("54m / (1h 30m) in m/s"),
        ("0.01".into(), "m/s".into())
    );
}

#[test]
fn fractional_named_units_match_symbols() {
    assert_eq!(converted("1/2 square metre"), ("0.5".into(), "m²".into()));
    assert_eq!(
        converted("1/2 cubic metres in L"),
        ("500".into(), "L".into())
    );
}

#[test]
fn reciprocal_does_not_determine_m() {
    assert_eq!(calc("1 / (2m)"), Outcome::Invalid(CalcError::AmbiguousUnit));
    assert_eq!(converted("1 / (2 metres)"), ("0.5".into(), "m^-1".into()));
    assert_eq!(converted("12 / (2 min)"), ("0.1".into(), "s^-1".into()));
}
