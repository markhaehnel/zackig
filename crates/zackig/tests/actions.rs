use std::time::Duration;
use zackig_core::{
    ActionError, AppAction, AppEntry, AppId, AppRequest, Catalog, Config, Event, Modifiers,
    Receipt, Row, Search, Session, action, direct_index,
};

fn entry() -> AppEntry {
    AppEntry {
        id: AppId("bundle:witness".into()),
        name: "Witness".into(),
        can_reveal: true,
    }
}

#[test]
fn stale_target() {
    let app = entry();
    let mut config = Config::default();
    config.aliases.insert("go".into(), app.name.clone());
    let mut session = Session::default();
    session.apply(Event::Open(None), Duration::ZERO);
    session.edit("go".into());
    let mut search = Search::new(Catalog::new([app.clone()]), &config);
    let id = search.rank(session.query(), 0).remove(0);
    let mut launches = Vec::new();
    let mut learned = Vec::new();
    for exclude in [true, false] {
        config.exclude = if exclude {
            vec![app.name.clone()]
        } else {
            vec![]
        };
        search.configure(&config);
        if !exclude {
            search.replace_catalog(Catalog::default());
        }
        let result = AppRequest::new(&search, &id, AppAction::Open).and_then(|request| {
            request.dispatch(|id, action| {
                launches.push(id.clone());
                Ok(Receipt {
                    id: id.clone(),
                    action,
                })
            })
        });
        if let Ok(receipt) = &result {
            learned.push(receipt.clone());
            session.apply(Event::Completed { restore: false }, Duration::ZERO);
        }
        assert_eq!(result, Err(ActionError::Unavailable));
        assert!(launches.is_empty());
        assert!(learned.is_empty());
        assert_eq!(session.query(), "go");
    }
}

#[test]
fn failed_or_mismatched_receipts_are_rejected() {
    let app = entry();
    let search = Search::new(Catalog::new([app.clone()]), &Config::default());
    for result in [
        Err(ActionError::Failed),
        Ok(Receipt {
            id: AppId("wrong".into()),
            action: AppAction::Open,
        }),
        Ok(Receipt {
            id: app.id.clone(),
            action: AppAction::New,
        }),
    ] {
        assert!(
            AppRequest::new(&search, &app.id, AppAction::Open)
                .unwrap()
                .dispatch(|_, _| result)
                .is_err()
        );
    }
}

#[test]
fn modifier_press_release_and_direct_index() {
    let mut app = entry();
    let shift = Modifiers {
        shift: true,
        primary: false,
    };
    let primary = Modifiers {
        shift: false,
        primary: true,
    };
    for (mods, expected, label) in [
        (shift, AppAction::New, "New ↵"),
        (Modifiers::default(), AppAction::Open, "Open ↵"),
        (primary, AppAction::Reveal, "Reveal ↵"),
        (Modifiers::default(), AppAction::Open, "Open ↵"),
    ] {
        let actual = action(&Row::App(app.clone()), mods).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(actual.label(), label);
    }
    app.can_reveal = false;
    assert_eq!(action(&Row::App(app), primary), None);
    assert_eq!(direct_index(0, 3..11), None);
    assert_eq!(direct_index(1, 3..11), Some(3));
    assert_eq!(direct_index(8, 3..11), Some(10));
    assert_eq!(direct_index(9, 3..11), None);
    assert_eq!(direct_index(10, 3..14), None);
}

#[test]
fn receipt_after_destination_blur_cannot_complete_a_new_activation() {
    use zackig_core::Effect;
    let mut session = Session::default();
    let now = Duration::ZERO;
    session.apply(Event::Open(None), now);
    let id = session.active().unwrap();
    session.edit("first".into());
    session.apply(Event::Blur(id), now);
    assert_eq!(session.apply(Event::Launched(id), now), [Effect::SyncQuery]);
    assert_eq!(session.query(), "");
    session.apply(Event::Open(None), now);
    session.edit("second".into());
    assert!(session.apply(Event::Launched(id), now).is_empty());
    assert_eq!(session.query(), "second");
    let id = session.active().unwrap();
    assert_eq!(
        session.apply(Event::Launched(id), now),
        [Effect::SyncQuery, Effect::Hide]
    );
}
