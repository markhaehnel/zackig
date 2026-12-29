//! Interactive, opt-in. AppKit must run on the main thread.
#[path = "support/witness.rs"]
mod disposable;
mod support;
use std::{
    fs, io,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use support::{FRONT, HIDDEN, Key, Observation, native};

fn main() {
    let exe = std::env::current_exe().unwrap();
    if exe.file_stem().unwrap() == "ZackigActionProbe" {
        #[cfg(target_os = "macos")]
        let root = exe.ancestors().nth(4).unwrap();
        #[cfg(windows)]
        let root = exe.parent().unwrap();
        disposable::witness(root.to_owned());
    } else {
        support::driver(desktop_round_trip);
    }
}

// Native launch returns a receipt, not a Child. Signal even on assertion
// failure, before the temporary profile and executable are removed.
struct StopWitness<'a>(&'a Path);
impl Drop for StopWitness<'_> {
    fn drop(&mut self) {
        let _ = fs::write(self.0.join("quit"), "");
        #[cfg(windows)]
        {
            let path = self.0.join("ZackigActionProbe.exe");
            let start = Instant::now();
            while path.exists()
                && fs::remove_file(&path).is_err()
                && start.elapsed() < Duration::from_secs(5)
            {
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

struct DesktopCase;
type TestError = io::Error;

impl DesktopCase {
    fn run(&self, profile: &Path) -> Result<Observation, TestError> {
        let root = profile.join("portable");
        fs::create_dir(&root)?;
        let target = disposable::portable(&root, std::env::current_exe()?);
        Ok(support::exercise(profile, false, |panel, b| {
            let pid = panel.child.id();
            b.toggle();
            panel.expect(FRONT);
            println!("Checking denied clipboard and composition");
            panel.send("decimal");
            panel.expect("status true true decimal");
            panel.await_row("calculation");
            panel.send("deny");
            assert_eq!(panel.reply(), "denying");
            native::key(pid, Key::Enter);
            wait(|| {
                panel.send("denied");
                panel.reply() == "denied true"
            });
            panel.expect("status true true decimal");
            panel.send("compose");
            panel.frame();
            native::key(pid, Key::Enter);
            panel.frame();
            panel.send("commit");
            panel.expect("status true true committed");
            native::key(pid, Key::Escape);
            panel.expect(HIDDEN);
            b.toggle();
            panel.expect("status true true committed");
            support::calculator(panel, b);

            b.toggle();
            panel.expect(FRONT);
            panel.send("disposable");
            panel.expect("status true true target");
            panel.await_row("app");
            let moved = profile.join("moved");
            fs::rename(&target, &moved).unwrap();
            native::key(pid, Key::Enter);
            wait(|| {
                panel.send("unavailable");
                panel.reply() == "unavailable true"
            });
            panel.expect("status true true target");
            assert!(ready(&root).is_none());
            fs::rename(moved, &target).unwrap();
            #[cfg(windows)]
            fs::write(root.join("driver"), b.child.id().to_string()).unwrap();
            panel.frame();
            let stop = StopWitness(&root);
            native::key(pid, Key::Enter);
            wait(|| ready(&root).is_some());
            panel.expect("status false false empty");
            drop(stop);
            wait(|| ready(&root).is_none());

            b.send("activate");
            b.expect(FRONT);
            println!("Passed composition, missing target recovery and Enter to two-window app");
        })
        .unwrap())
    }
}

fn ready(root: &Path) -> Option<String> {
    root.read_dir().unwrap().flatten().find_map(|e| {
        if !e.file_name().to_string_lossy().starts_with("ready-") {
            return None;
        }
        fs::read_to_string(e.path())
            .ok()
            .filter(|s| matches!(s.as_str(), "one" | "two"))
    })
}

fn wait(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "timeout waiting for desktop action"
        );
        thread::sleep(Duration::from_millis(25));
    }
}

fn desktop_round_trip() {
    let profile = tempfile::tempdir().unwrap();
    let exit = DesktopCase.run(profile.path()).unwrap();
    exit.verify();
    profile.close().unwrap();
    println!("desktop_round_trip passed");
}
