use std::time::Duration;
use zackig_calc::{EvalContext, FormatOptions, Outcome, Value, evaluate, format_value};
use zackig_core::{Confirmation, Direction, Event, Router, Session};

fn preview(session: &Session) -> Value {
    let context = EvalContext {
        ans: session.ans().cloned(),
        prefix: session.prefix().cloned(),
        ..Default::default()
    };
    let Outcome::Value(value) = evaluate(session.query(), &context) else {
        panic!("no preview")
    };
    value
}

fn display(session: &Session) -> String {
    format_value(&preview(session), &FormatOptions::new("en-US", "en-US", 10)).display
}

fn tab(input: &str) -> Session {
    let mut session = Session::default();
    session.apply(Event::Open(None), Duration::ZERO);
    let mut router = Router::new(session.active().unwrap());
    session.edit(input.into());
    let id = router.begin_session(&mut session);
    assert!(session.confirm(id, preview(&session), Confirmation::Tab(display(&session))));
    session
}

fn tab_then_append(input: &str, suffix: &str) -> String {
    let mut s = tab(input);
    s.edit_from(s.query().len(), format!("{}{suffix}", s.query()));
    display(&s)
}

#[test]
fn rounded_prefix() {
    assert_eq!(tab_then_append("1 / 3", " * 3"), "1");
    let mut s = tab("1 / 3");
    let rounded = s.query().to_owned();
    s.edit(rounded.clone());
    s.edit_from(rounded.len(), format!("{rounded} * 3"));
    assert_eq!(display(&s), "0.9999999999");
    s.edit("0.3".into());
    s.edit_from(3, "0.3 * 3".into());
    assert_eq!(display(&s), "0.9");
    s.edit("ans * 3".into());
    assert_eq!(display(&s), "1");
}

#[test]
fn rounded_prefix_typed_operands() {
    let mut s = tab("12 inch in mm");
    s.edit("ans / 2".into());
    assert_eq!(display(&s), "152.4 mm");
    s.edit("3 m + ans".into());
    assert_eq!(display(&s), "3.3048 m");
    assert_eq!(tab_then_append("1 h", " + 30 m"), "1.5 h");
    assert_eq!(tab_then_append("23:30 + 2h", " + 30 m"), "02:00 (+1 day)");
    assert_eq!(tab_then_append("22:00 to 06:00", " in minutes"), "480 min");
    let mut s = tab("1 h");
    s.edit("30 m + ans".into());
    assert_eq!(display(&s), "90 min");
    s.edit("ans in m".into());
    assert_eq!(display(&s), "60 min");
}

#[test]
fn rounded_prefix_lifetime() {
    let mut s = tab("1/3");
    let now = Duration::ZERO;
    let activation = s.active().unwrap();
    s.apply(Event::Escape, now);
    s.apply(Event::Open(None), now);
    assert!(s.prefix().is_some());
    let mut router = Router::new(s.active().unwrap());
    let stale = router.begin_session(&mut s);
    s.edit("2".into());
    assert!(!s.confirm(stale, preview(&s), Confirmation::Copy));
    let id = router.begin_session(&mut s);
    assert!(!s.confirm(stale, preview(&s), Confirmation::Copy));
    assert_ne!(activation, id.activation);
    assert_eq!(s.ans(), Some(&preview(&tab("1/3"))));
    assert!(s.confirm(id, preview(&s), Confirmation::Copy));
    s.apply(Event::Completed { restore: true }, now);
    s.apply(Event::Open(None), now);
    assert!(s.navigate(Direction::Up));
    assert_eq!(s.query(), "2");
    assert!(s.navigate(Direction::Up));
    assert_eq!(s.query(), "2");
    s.edit("ans + 1".into());
    assert_eq!(display(&s), "3");
    s.apply(Event::Quit, now);
    assert!(s.ans().is_none());
    let mut s = tab("1/3");
    let id = s.active().unwrap();
    s.apply(Event::Escape, now);
    s.apply(Event::Expire(id), Duration::from_secs(30));
    assert!(s.prefix().is_none());
    assert!(s.ans().is_some());
}

#[test]
fn rounded_prefix_reveal_skips_history() {
    for blurred in [false, true] {
        let mut s = tab("1/3");
        let now = Duration::ZERO;
        let id = s.active().unwrap();
        if blurred {
            s.apply(Event::Blur(id), now);
        }
        let effects = s.apply(Event::Revealed(id), now);
        assert!(effects.contains(&zackig_core::Effect::SyncQuery));
        assert_eq!(effects.contains(&zackig_core::Effect::Hide), !blurred);
        assert!(s.active().is_none());
        assert!(s.prefix().is_none());
        assert!(s.ans().is_some());
        s.apply(Event::Open(None), now);
        assert!(s.query().is_empty());
        assert!(!s.navigate(Direction::Up));
    }
}

#[test]
fn history_restores_bound_operand() {
    for (input, suffix, expected) in [("10000", " + 1", "10,001"), ("1/3", " * 3", "1")] {
        let mut s = tab(input);
        let query = format!("{}{suffix}", s.query());
        s.edit_from(s.query().len(), query.clone());
        let id = Router::new(s.active().unwrap()).begin_session(&mut s);
        assert!(s.confirm(id, preview(&s), Confirmation::Copy));
        s.apply(Event::Completed { restore: true }, Duration::ZERO);
        s.apply(Event::Open(None), Duration::ZERO);
        assert!(s.navigate(Direction::Up));
        assert_eq!(s.query(), query);
        assert_eq!(display(&s), expected);
        assert!(s.navigate(Direction::Down));
        assert!(s.prefix().is_none());
        assert!(s.navigate(Direction::Up));
        s.edit(query);
        assert!(s.prefix().is_none());
    }
}
