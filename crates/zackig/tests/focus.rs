mod support;

fn main() {
    support::driver(|| {
        let profile = tempfile::tempdir().unwrap();
        let calculator = std::env::args().any(|arg| arg == "calculator");
        if let Some(run) = support::exercise(profile.path(), calculator, |_, _| ()) {
            run.verify();
        }
        profile.close().unwrap();
    });
}
