use zackig_calc::{CalcError, EvalContext, Outcome, evaluate};
use zackig_core::{
    Activation, AppEntry, AppId, Catalog, Config, Modifiers, Router, Row, Search, action,
};

fn calc(input: &str) -> Outcome {
    evaluate(input, &EvalContext::default())
}

fn search(alias: bool) -> Search {
    let mut config = Config::default();
    if alias {
        config.aliases.insert("2+2".into(), "Vim".into());
    }
    Search::new(
        Catalog::new(["Vim", "2+2 Helper", "2+2 Editor"].map(|name| AppEntry {
            name: name.into(),
            id: AppId(name.into()),
            can_reveal: true,
        })),
        &config,
    )
}

#[test]
fn late_answer() {
    let mut router = Router::new(Activation(1));
    let a = router.begin("1+2");
    let old = calc("1+2");
    let b = router.begin("3+4");
    assert!(router.accept(b, calc("3+4")));
    assert!(!router.accept(a, old));
    let Outcome::Value(expected) = calc("7") else {
        panic!()
    };
    assert!(matches!(router.row(b, 0), Some(Row::Calculation(value)) if value == &expected));
    assert!(router.row(a, 0).is_none());
    let repeat = router.begin("3+4");
    assert_ne!(b, repeat);
    assert!(router.rows().is_empty());
    assert!(router.row(b, 0).is_none());
    router.dismiss();
    assert!(!router.accept(repeat, calc("3+4")));
    let pending_copy = router.row(repeat, 0);
    assert!(pending_copy.is_none());
    let mut reopened = Router::new(Activation(2));
    let fresh = reopened.begin("1+2");
    assert_eq!(a.revision, fresh.revision);
    assert!(!reopened.accept(a, calc("1+2")));
}

#[test]
fn late_answer_merges_only_below_eligible_aliases() {
    for alias in [true, false] {
        let mut router = Router::new(Activation(1));
        let id = router.begin("2+2");
        router.refresh_apps(&search(alias), 0);
        assert!(router.row(id, 0).unwrap().app().is_some());
        assert!(!router.can_learn(id));
        assert!(router.accept(id, calc("2+2")));
        assert!(!router.can_learn(id));
        assert!(matches!(
            router.row(id, usize::from(alias)),
            Some(Row::Calculation(_))
        ));
        if alias {
            assert_eq!(router.row(id, 0).unwrap().app().unwrap().name, "Vim");
        }
        assert_eq!(
            router.rows().last().unwrap().app().unwrap().name,
            "2+2 Helper"
        );
    }
}

#[test]
fn late_answer_distinguishes_app_partial_and_error() {
    let mut router = Router::new(Activation(1));
    for input in ["2+", "sqrt("] {
        let id = router.begin(input);
        assert!(router.accept(id, calc(input)));
        assert!(router.rows().is_empty());
        assert!(!router.can_learn(id));
    }
    let id = router.begin("Vim");
    router.refresh_apps(&search(false), 0);
    assert!(router.accept(id, calc("Vim")));
    assert!(router.can_learn(id));
    assert_eq!(router.rows().len(), 1);
    assert!(router.row(id, 0).unwrap().app().is_some());
    let bad = router.begin("1/0");
    assert!(router.accept(bad, calc("1/0")));
    assert!(matches!(
        router.rows(),
        [Row::Error(CalcError::DivisionByZero)]
    ));
    assert!(action(&router.rows()[0], Modifiers::default()).is_none());
    assert!(!router.can_learn(id));
}

#[test]
fn late_answer_launch_before_classification_learns_only_app_queries() {
    use zackig_core::{AppAction, Receipt};
    let mut index = zackig::Index::default();
    index.search = search(false);
    let mut router = Router::new(Activation(1));
    let receipt = Receipt {
        action: AppAction::Open,
        id: AppId("Vim".into()),
    };
    // A provider can recognize an otherwise learnable app name.
    let id = router.begin("Vim");
    assert!(router.accept(id, calc("42")));
    let classified = router
        .launch_query(id)
        .unwrap()
        .app_query(&EvalContext::default());
    index
        .finish_launch(classified.as_deref(), Ok(receipt.clone()), 1)
        .unwrap();
    assert!(index.search.learning().statistics().next().is_none());

    let id = router.begin("2+2");
    let pending = router.launch_query(id).unwrap();
    router.dismiss();
    assert!(pending.app_query(&EvalContext::default()).is_none());

    let id = router.begin("Vim");
    router.refresh_apps(&index.search, 0);
    let pending = router.launch_query(id).unwrap();
    assert!(!router.can_learn(id));
    // A successful launch may blur and dismiss the original preview first.
    router.dismiss();
    assert!(router.launch_query(id).is_none());
    assert!(index.search.learning().favorite("Vim").is_none());
    let classified = pending.app_query(&EvalContext::default());
    index
        .finish_launch(classified.as_deref(), Ok(receipt.clone()), 2)
        .unwrap();
    assert_eq!(index.search.learning().favorite("Vim"), Some(&receipt.id));
    assert_eq!(index.search.learning().statistics().next().unwrap().1, 1);
}

#[test]
fn measurements_never_train_app_queries() {
    let mut router = Router::new(Activation(1));
    for input in [
        "1GiB in MB",
        "1kg + 1m",
        "1h 30m",
        "3ft in",
        "2°C in °",
        "2kg i",
        "2kg * sqrt",
        "2kg * sq",
        "3ft to m/s +",
    ] {
        let id = router.begin(input);
        let pending = router.launch_query(id).unwrap();
        assert!(
            pending.app_query(&EvalContext::default()).is_none(),
            "{input}"
        );
        assert!(router.accept(id, calc(input)));
        assert!(!router.can_learn(id), "{input}");
    }
}

#[test]
fn time_expressions_never_train_app_queries() {
    let mut router = Router::new(Activation(1));
    for input in [
        "08:0",
        "08:00 + 30m",
        "today + 1 da",
        "14:00 Berlin in America/New_York",
        "02:00 Atlantis",
    ] {
        let id = router.begin(input);
        let pending = router.launch_query(id).unwrap();
        assert!(
            pending.app_query(&EvalContext::default()).is_none(),
            "{input}"
        );
        assert!(router.accept(id, calc(input)));
        assert!(!router.can_learn(id), "{input}");
    }
}
