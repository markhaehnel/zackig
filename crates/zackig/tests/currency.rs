use zackig::RateCache;
use zackig_calc::{
    CalcError, EvalContext, FormatOptions, Outcome, RateTable, Value, evaluate, format_value,
};
use zackig_core::{Activation, Router};

#[test]
fn offline_rates() {
    let dir = tempfile::tempdir().unwrap();
    let cache = RateCache::new(dir.path());
    assert!(cache.load().is_none());
    let mut ctx = EvalContext {
        now: "2026-03-13T00:00:01Z[UTC]".parse().unwrap(),
        currency_enabled: true,
        ..Default::default()
    };
    let unavailable = Outcome::Invalid(CalcError::RateUnavailable);
    assert_eq!(evaluate("100 USD in GBP", &ctx), unavailable);
    let rows: Vec<(&str, &str, &str)> =
        serde_json::from_str(include_str!("fixtures/rates.json")).unwrap();
    let table = RateTable::new("EUR", &rows).unwrap();
    cache.save(&table, 123).unwrap();
    for invalid in ["", "-1", "0", "nan", "1.1.1", "1,23", "1e9"] {
        assert!(RateTable::new("EUR", &[("USD", invalid, "2026-03-10")]).is_err());
    }
    assert!(RateTable::new("EUR", &[]).is_err());
    assert!(RateTable::new("EUR", &[rows[0], rows[0]]).is_err());
    assert!(RateTable::new("EUR", &[("USD", "1", "2026-02-29")]).is_err());

    // Restart from disk. Neither cache nor evaluator has a network transport.
    let (rates, saved) = RateCache::new(dir.path()).load().unwrap();
    assert_eq!(saved, 123);
    ctx.rates = Some(rates);
    let options = FormatOptions::new("en-US", "en-US", 10);
    let value = |s| match evaluate(s, &ctx) {
        Outcome::Value(v) => v,
        other => panic!("{s}: {other:?}"),
    };
    let converted = |s| format_value(&value(s), &options).formatted;
    assert_eq!(converted("100 USD in GBP"), "64 GBP");
    assert_eq!(converted("64 gbp to usd"), "100 USD");
    assert_eq!(converted("1 EUR to USD"), "1.25 USD");
    assert_eq!(converted("100 USD + 10% in GBP"), "70.4 GBP");
    assert_eq!(converted("10% off 100 USD in GBP"), "57.6 GBP");
    assert_eq!(converted("1/2 USD to GBP"), "0.32 GBP");
    assert_eq!(evaluate("1 USD to JPY", &ctx), unavailable);
    assert_eq!(
        evaluate("1 USD + 1 GBP", &ctx),
        Outcome::Invalid(CalcError::Dimensions)
    );
    assert_eq!(evaluate("1 FOO to EUR", &ctx), Outcome::NoMatch);
    let answer = value("100 USD in GBP");
    let formats = format_value(&answer, &options);
    assert_eq!(formats.plain, "64");
    assert_eq!(formats.display, "64 GBP");
    let Value::Money(money) = &answer else {
        panic!()
    };
    let hint = money.rate_hint(ctx.now.timestamp()).unwrap();
    assert!(
        hint.contains("2026-03-10") && hint.contains("2026-03-11") && hint.contains("stale"),
        "{hint}"
    );
    assert!(
        !money
            .rate_hint("2026-03-13T00:00:00Z".parse().unwrap())
            .unwrap()
            .contains("stale")
    );
    let mut router = Router::new(Activation(1));
    for input in ["1 USD in GB", "1 USD in GBP", "1 USD + sq"] {
        let id = router.begin(input);
        assert!(router.launch_query(id).unwrap().app_query(&ctx).is_none());
        assert!(router.accept(id, evaluate(input, &ctx)));
        assert!(!router.can_learn(id));
    }
    ctx.ans = Some(answer);
    let Outcome::Value(resumed) = evaluate("ans to USD", &ctx) else {
        panic!()
    };
    assert_eq!(format_value(&resumed, &options).formatted, "100 USD");
    ctx.currency_enabled = false;
    assert_eq!(evaluate("100 USD in GBP", &ctx), Outcome::NoMatch);
    assert!(!matches!(evaluate("ans", &ctx), Outcome::Value(_)));
}

#[test]
fn offline_rates_repair_corrupted_cache() {
    let dir = tempfile::tempdir().unwrap();
    let cache = RateCache::new(dir.path());
    let table = RateTable::new("EUR", &[("GBP", "0.1234567890123456789", "2026-03-10")]).unwrap();
    cache.save(&table, 123).unwrap();
    cache.save(&table, 456).unwrap();
    assert_eq!(cache.load().unwrap().1, 456);
    std::fs::write(dir.path().join("rates.redb"), b"broken").unwrap();
    assert!(cache.load().is_none());
    cache.save(&table, 789).unwrap();
    let (loaded, saved) = cache.load().unwrap();
    assert_eq!(saved, 789);
    assert!(loaded.rows().eq(table.rows()));
}

#[test]
fn currency_input_accepts_symbols_and_local_names() {
    let rates = RateTable::new(
        "EUR",
        &[
            ("USD", "1.25", "2026-03-10"),
            ("GBP", "0.80", "2026-03-10"),
            ("CHF", "0.95", "2026-03-10"),
            ("CAD", "1.50", "2026-03-10"),
            ("JPY", "160", "2026-03-10"),
        ],
    )
    .unwrap();
    let mut ctx = EvalContext {
        currency_enabled: true,
        rates: Some(rates.into()),
        ..Default::default()
    };
    for (input, canonical) in [
        ("5€ in $", "5 EUR in USD"),
        ("€5 in USD", "5 EUR in USD"),
        ("$ 5 to €", "5 USD to EUR"),
        ("5£ in €", "5 GBP in EUR"),
        ("5,50 € in $", "5.5 EUR in USD"),
        ("£5 in Euro", "5 GBP in EUR"),
        ("5 British pounds to Japanese yen", "5 GBP to JPY"),
        ("5 Euro in Dollar", "5 EUR in USD"),
        ("5 EUROS TO Dollars", "5 EUR to USD"),
        ("5 Pfund in Euro", "5 GBP in EUR"),
        ("5 pounds in Euro", "5 GBP in EUR"),
        ("5 Euro in pounds", "5 EUR in GBP"),
        ("5 Schweizer Franken in Euro", "5 CHF in EUR"),
        ("€5 to Swiss francs", "5 EUR to CHF"),
        ("5 Dollar in Yen", "5 USD in JPY"),
        ("¥ 5 to $", "5 JPY to USD"),
        ("5 Canadian dollars to US dollars", "5 CAD to USD"),
        ("5 Kanadische Dollar in US-Dollar", "5 CAD in USD"),
        ("1/2 Euro + 10% in $", "1/2 EUR + 10% in USD"),
        ("5 pounds in kg", "5 lb in kg"),
        ("5 kg in pounds", "5 kg in lb"),
    ] {
        let expected = evaluate(canonical, &ctx);
        assert!(matches!(expected, Outcome::Value(_)), "{canonical}");
        assert_eq!(evaluate(input, &ctx), expected, "{input}");
    }
    for query in [
        "Dollar",
        "Euro Truck Simulator",
        "Swiss Franc",
        "Canadian Dollar",
    ] {
        assert_eq!(evaluate(query, &ctx), Outcome::NoMatch, "{query}");
    }
    assert!(RateTable::new("EUR", &[("Dollar", "1.25", "2026-03-10")]).is_err());
    ctx.currency_enabled = false;
    for input in ["5€ in $", "$5 to Euro", "5 Euro in Dollar"] {
        assert_eq!(evaluate(input, &ctx), Outcome::NoMatch, "{input}");
    }
}
