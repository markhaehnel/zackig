use dashu_ratio::RBig;
use zackig_calc::{CalcError, EvalContext, Number, Outcome, Value, evaluate};

fn calc(input: &str) -> Outcome {
    evaluate(input, &EvalContext::default())
}
fn exact(input: &str) -> RBig {
    let Outcome::Value(Value::Scalar(Number::Exact(x))) = calc(input) else {
        panic!("expected exact answer for {input}")
    };
    x
}

#[test]
fn exact_math() {
    assert_eq!(exact("1 / 3 * 3"), 1.into());
    assert_eq!(exact("2^64 + 1 - 2^64"), 1.into());
    for (input, fraction) in [
        ("0.1 + 0.2", "3/10"),
        ("15% of 240", "36"),
        ("149.99 + 19%", "1784881/10000"),
        ("15% off 200", "170"),
        ("sqrt(144)", "12"),
        ("2^3^2", "512"),
        ("-2^2", "-4"),
        ("sqrt(4/9)", "2/3"),
        ("2^-3", "1/8"),
        ("200 - 10%", "180"),
        ("1,234", "617/500"),
        ("1.234,56", "30864/25"),
        ("1,234.56", "30864/25"),
        ("((2+3)*4)", "20"),
    ] {
        assert_eq!(exact(input), fraction.parse::<RBig>().unwrap(), "{input}");
    }
}

#[test]
fn reference_digits() {
    let ctx = EvalContext {
        precision: 32,
        ..Default::default()
    };
    for (input, reference) in [
        ("sqrt(2)", "1.4142135623730950488016887242"),
        ("sin(1)", "0.84147098480789650665250232163"),
        ("sin(1 radian)", "0.84147098480789650665250232163"),
        ("log10(100)", "2"),
    ] {
        let Outcome::Value(Value::Scalar(Number::Approx(x))) = evaluate(input, &ctx) else {
            panic!("{input}")
        };
        assert_eq!(
            x.with_precision(29).value(),
            reference.parse::<dashu_float::DBig>().unwrap(),
            "{input}"
        );
    }
}

#[test]
fn guards() {
    for input in [
        "1,23.45",
        "1.2345,67",
        "1..2",
        "1.23.456",
        "1,2,3",
        "1/0",
        "sqrt(-1)",
        "log10(0)",
        "0^-1",
        "0^0",
    ] {
        assert!(matches!(calc(input), Outcome::Invalid(_)), "{input}");
    }
    for input in [
        "2^999999999",
        "10^4096",
        "(2^1000)^1000",
        &"(".repeat(65),
        &"1".repeat(4097),
    ] {
        assert_eq!(calc(input), Outcome::Invalid(CalcError::Limit), "{input}");
    }
    assert!(matches!(calc("10^4095"), Outcome::Value(_)));
    assert_eq!(calc("visual studio"), Outcome::NoMatch);
    for input in ["1 +", "sqrt(", "(1+2", "15% of", "1,", "1/0 +"] {
        assert_eq!(calc(input), Outcome::Incomplete, "{input}");
    }
}

#[test]
fn boundaries_and_cancellation() {
    let ctx = EvalContext::default();
    ctx.cancelled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(evaluate("sqrt(2)", &ctx), Outcome::Incomplete);
    assert_eq!(
        exact(&format!("{}1{}", "(".repeat(64), ")".repeat(64))),
        1.into()
    );
    assert_eq!(exact(&format!("{}1", "1+".repeat(2047))), 2048.into());
    assert_eq!(
        exact("1,234,567.89"),
        "123456789/100".parse::<RBig>().unwrap()
    );
    assert_eq!(exact("-.5 + ,5"), 0.into());
    assert_eq!(
        calc("1 / sin(0)"),
        Outcome::Invalid(CalcError::DivisionByZero)
    );
    assert_eq!(
        calc("sqrt(2)^999999999"),
        Outcome::Invalid(CalcError::Limit)
    );
    assert_eq!(calc("1.2,3"), Outcome::Invalid(CalcError::Grouping));
    assert_eq!(calc("sqrt(-1)"), Outcome::Invalid(CalcError::Domain));
    assert_eq!(
        calc("2^(-9223372036854775808)"),
        Outcome::Invalid(CalcError::Limit)
    );
    for input in ["ln(1)", "tan(0)", "cos(0)", "sqrt(2)^2", "(sin(1)-1)^3"] {
        assert!(
            matches!(
                calc(input),
                Outcome::Value(Value::Scalar(Number::Approx(_)))
            ),
            "{input}"
        );
    }
}

#[test]
fn repeated_thousands_groups() {
    for text in ["1,234,567", "1.234.567"] {
        assert_eq!(exact(text), 1234567.into());
    }
    for text in ["1,234,56", "1,234.567,890", "1234.567.890"] {
        assert_eq!(calc(text), Outcome::Invalid(CalcError::Grouping));
    }
}
