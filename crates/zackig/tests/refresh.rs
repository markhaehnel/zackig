use jiff::Timestamp;
use std::sync::Mutex;
use zackig::{FeedError, Frankfurter, RateCache, RateSource, Refresh, RefreshAction, Transport};

const VALID: &[u8] = br#"[
{"date":"2026-03-13","base":"EUR","quote":"USD","rate":1.1234567890123456789},
{"date":"2026-03-12","base":"EUR","quote":"GBP","rate":0.8},
{"date":"2026-03-13","base":"EUR","quote":"XAU","rate":0.00031}
]"#;

struct Fake<'a>(&'a Mutex<Vec<String>>, &'a [u8]);
impl Transport for Fake<'_> {
    async fn get(&self, url: &str) -> Result<Vec<u8>, FeedError> {
        self.0.lock().unwrap().push(url.to_owned());
        Ok(self.1.to_vec())
    }
}

fn now() -> Timestamp {
    "2026-03-13T16:00:00Z".parse().unwrap()
}

#[test]
fn disable_during_refresh() {
    let calls = Mutex::new(Vec::new());
    let source = Frankfurter(Fake(&calls, VALID));
    let mut refresh = Refresh::default();
    let time = now();
    assert_eq!(refresh.tick(time, false), RefreshAction::Idle);
    let requests = calls.lock().unwrap().clone();
    assert_eq!(requests.len(), 0);
    let RefreshAction::Fetch(first) = refresh.tick(time, true) else {
        panic!()
    };
    let reply = futures_lite::future::block_on(source.fetch()).unwrap();
    assert_eq!(refresh.tick(time, true), RefreshAction::Idle);
    assert_eq!(
        &*calls.lock().unwrap(),
        &["https://api.frankfurter.dev/v2/rates?base=EUR"]
    );
    assert_eq!(refresh.tick(time, false), RefreshAction::Cancel);
    let RefreshAction::Fetch(second) = refresh.tick(time, true) else {
        panic!()
    };
    assert!(refresh.complete(first, time, Ok(reply.clone())).is_none());
    assert!(refresh.complete(second, time, Ok(reply)).is_some());
}

#[test]
fn daily_schedule_outage_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let cache = RateCache::new(dir.path());
    let time = now();
    let later = |hours| time + jiff::SignedDuration::from_hours(hours);
    let calls = Mutex::new(Vec::new());
    let table = futures_lite::future::block_on(Frankfurter(Fake(&calls, VALID)).fetch()).unwrap();
    assert_eq!(table.rows().count(), 2);
    assert_eq!(table.rows().last().unwrap().1, "1.1234567890123456789");
    cache.save(&table, time.as_second()).unwrap();
    let mut refresh = Refresh::default();
    let old = refresh.restore(time, cache.load().unwrap()).unwrap();
    assert_eq!(refresh.tick(later(23), true), RefreshAction::Idle);
    let RefreshAction::Fetch(id) = refresh.tick(later(24), true) else {
        panic!()
    };
    assert!(
        refresh
            .complete(id, later(24), Err(FeedError::Network))
            .is_none()
    );
    assert_eq!(refresh.tick(later(24), true), RefreshAction::Idle);
    let after_failure = |minutes| later(24) + jiff::SignedDuration::from_mins(minutes);
    assert_eq!(refresh.tick(after_failure(14), true), RefreshAction::Idle);
    let RefreshAction::Fetch(retry) = refresh.tick(after_failure(15), true) else {
        panic!()
    };
    assert!(
        refresh
            .complete(retry, after_failure(15), Err(FeedError::Invalid))
            .is_none()
    );
    assert_eq!(refresh.tick(after_failure(44), true), RefreshAction::Idle);
    assert!(matches!(
        refresh.tick(after_failure(45), true),
        RefreshAction::Fetch(_)
    ));
    assert!(old.rows().eq(cache.load().unwrap().0.rows()));
    let money = old
        .convert(
            &zackig_calc::Number::Exact(1.into()),
            zackig_calc::Code::parse("EUR").unwrap(),
            zackig_calc::Code::parse("USD").unwrap(),
        )
        .unwrap();
    assert!(money.rate_hint(later(72)).unwrap().contains("stale"));
}

#[test]
fn invalid_or_future_data_never_publishes() {
    let calls = Mutex::new(Vec::new());
    for bytes in [
        b"[]".as_slice(),
        b"broken",
        br#"[{"date":"2026-03-13","base":"EUR","quote":"USD","rate":-1}]"#,
        br#"[{"date":"2026-03-13","base":"GBP","quote":"USD","rate":1}]"#,
        br#"[{"date":"2026-03-13","base":"EUR","quote":"XAU","rate":1}]"#,
    ] {
        assert!(futures_lite::future::block_on(Frankfurter(Fake(&calls, bytes)).fetch()).is_err());
    }
    let dir = tempfile::tempdir().unwrap();
    let cache = RateCache::new(dir.path());
    let future = zackig_calc::RateTable::new("EUR", &[("USD", "1", "2026-03-14")]).unwrap();
    cache.save(&future, now().as_second()).unwrap();
    let mut refresh = Refresh::default();
    assert!(refresh.restore(now(), cache.load().unwrap()).is_none());
    let RefreshAction::Fetch(id) = refresh.tick(now(), true) else {
        panic!()
    };
    assert!(refresh.complete(id, now(), Ok(future)).is_none());
}

#[test]
#[ignore = "explicit opt-in only, sends one HTTPS request to Frankfurter"]
fn live_table() {
    use zackig_calc::{EvalContext, Outcome, Value, evaluate};
    let dir = tempfile::tempdir().unwrap();
    let cache = RateCache::new(dir.path());
    assert!(cache.load().is_none());
    let mut refresh = Refresh::default();
    let RefreshAction::Fetch(id) = refresh.tick(Timestamp::now(), true) else {
        panic!()
    };
    let reply = futures_lite::future::block_on(zackig::fetch_once(Frankfurter(zackig::Https)))
        .expect("single live fetch");
    let time = Timestamp::now();
    let table = refresh
        .complete(id, time, Ok(reply))
        .expect("valid dated rates");
    assert!(table.rows().count() > 0);
    cache.save(&table, time.as_second()).unwrap();

    let mut restart = Refresh::default();
    let loaded = RateCache::new(dir.path()).load().unwrap();
    let mut context = EvalContext {
        rates: Some(restart.restore(time, loaded).unwrap()),
        currency_enabled: true,
        ..Default::default()
    };
    assert_eq!(restart.tick(time, true), RefreshAction::Idle);
    let Outcome::Value(Value::Money(value)) = evaluate("1 EUR to USD", &context) else {
        panic!()
    };
    assert!(value.rate_hint(time).is_some());
    context.currency_enabled = false;
    assert_eq!(
        restart.tick(time + jiff::SignedDuration::from_hours(48), false),
        RefreshAction::Idle
    );
    assert_eq!(evaluate("1 EUR to USD", &context), Outcome::NoMatch);
}

#[test]
fn dropping_fetch_cancels_pending_transport() {
    use std::{sync::mpsc, time::Duration};
    struct Pending(mpsc::Sender<&'static str>);
    impl Drop for Pending {
        fn drop(&mut self) {
            let _ = self.0.send("dropped");
        }
    }
    impl Transport for Pending {
        async fn get(&self, _: &str) -> Result<Vec<u8>, FeedError> {
            self.0.send("started").unwrap();
            std::future::pending().await
        }
    }
    let (tx, rx) = mpsc::channel();
    let mut request = Box::pin(zackig::fetch_once(Frankfurter(Pending(tx))));
    assert!(
        futures_lite::future::block_on(futures_lite::future::poll_once(&mut request)).is_none()
    );
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "started");
    drop(request);
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "dropped");
}

#[test]
fn transport_diagnostics_preserve_only_error_categories() {
    struct Failing(FeedError);
    impl Transport for Failing {
        async fn get(&self, _: &str) -> Result<Vec<u8>, FeedError> {
            Err(self.0)
        }
    }
    for failure in [
        FeedError::Timeout,
        FeedError::Connect,
        FeedError::Status(429),
        FeedError::Body,
    ] {
        let reply =
            futures_lite::future::block_on(zackig::fetch_once(Frankfurter(Failing(failure))));
        assert_eq!(reply.unwrap_err(), failure);
    }
}

#[test]
fn validate_and_omit_optional_eur_identity() {
    let calls = Mutex::new(Vec::new());
    let parse = |extra: &str| {
        let json =
            format!(r#"[{{"date":"2026-03-13","base":"EUR","quote":"USD","rate":1.25}},{extra}]"#);
        futures_lite::future::block_on(Frankfurter(Fake(&calls, json.as_bytes())).fetch())
    };
    let identity = r#"{"date":"2026-03-13","base":"EUR","quote":"EUR","rate":1.0}"#;
    for rate in ["1", "1.0", "1.000"] {
        let table = parse(&identity.replace("1.0", rate)).unwrap();
        assert_eq!(table.rows().count(), 1);
        assert_eq!(table.rows().next().unwrap().0.as_str(), "USD");
    }
    for rate in ["0", "-1", "1.000000000000000001", "10", r#""1.0""#] {
        assert!(parse(&identity.replace("1.0", rate)).is_err());
    }
    assert!(parse(&format!("{identity},{identity}")).is_err());
    assert!(parse(&identity.replace("2026-03-13", "2026-02-29")).is_err());
    assert!(parse(&identity.replace("2026-03-13", "9999-12-31")).is_err());
}
