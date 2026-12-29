//! Opt-in native dispatch check. Copy only this executable into an isolated
//! portable app, and never act on the machine's installed applications.
use gpui_kit::{AppContext, WindowOptions};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zackig_core::{ActionError, AppAction, AppId};
use zackig_platform::{Desktop, Discovery, NativeDesktop};

fn main() {
    let exe = std::env::current_exe().unwrap();
    if exe.file_stem().unwrap() == "ZackigActionProbe" {
        #[cfg(target_os = "macos")]
        let root = exe.ancestors().nth(4).unwrap();
        #[cfg(windows)]
        let root = exe.parent().unwrap();
        witness(root.to_path_buf());
    } else if std::env::args().any(|a| a == "--ignored") {
        exercise(exe);
    }
}

fn witness(root: PathBuf) {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let open = |cx: &mut gpui_kit::App| {
                gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                    cx.new(|cx| zackig::Panel::new(window, cx))
                })
            };
            let first = open(cx);
            let last = open(cx);
            cx.spawn(async move |cx| {
                let first = first.await.unwrap().0;
                let last = last.await.unwrap().0;
                let start = Instant::now();
                let ready = root.join(format!("ready-{}", std::process::id()));
                let mut minimized = false;
                while root.exists()
                    && !root.join("quit").exists()
                    && start.elapsed() < Duration::from_secs(60)
                {
                    cx.update(|cx| {
                        let one = first
                            .update(cx, |_, w, _| NativeDesktop::new(w).unwrap().key())
                            .unwrap();
                        let two = last
                            .update(cx, |_, w, _| NativeDesktop::new(w).unwrap().key())
                            .unwrap();
                        #[cfg(windows)]
                        if one || two {
                            // Only our disposable foreground app grants its driver.
                            let driver = fs::read_to_string(root.join("driver")).unwrap().parse().unwrap();
                            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(driver); }
                        }
                        if !ready.exists() && (one || two) {
                            fs::write(&ready, if two { "two" } else { "one" }).unwrap();
                        }
                        if !minimized && root.join("minimize").exists() {
                            for h in [first, last] {
                                h.update(cx, |_, w, _| w.minimize_window()).unwrap();
                            }
                            minimized = true;
                        }
                        if minimized {
                            if !one && !two {
                                let _ = fs::write(root.join("away"), "");
                            } else if root.join("away").exists() {
                                let _ = fs::write(root.join("back"), "");
                            }
                        }
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                }
                let _ = fs::remove_file(ready);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

fn wait(condition: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !condition() {
        if start.elapsed() >= Duration::from_secs(8) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

fn exercise(exe: PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    #[cfg(target_os = "macos")]
    let target = {
        let bundle = root.join("ZackigActionProbe.app");
        let contents = bundle.join("Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::copy(exe, contents.join("MacOS/ZackigActionProbe")).unwrap();
        fs::write(
            contents.join("Info.plist"),
            format!(
                r#"<?xml version="1.0"?>
          <plist version="1.0"><dict>
          <key>CFBundleIdentifier</key><string>test.zackig.action{}</string>
          <key>CFBundlePackageType</key><string>APPL</string>
          <key>CFBundleExecutable</key><string>ZackigActionProbe</string>
          </dict></plist>"#,
                std::process::id()
            ),
        )
        .unwrap();
        bundle
    };
    #[cfg(windows)]
    let target = {
        let path = root.join("ZackigActionProbe.exe");
        fs::copy(exe, &path).unwrap();
        path
    };
    #[cfg(windows)]
    fs::write(root.join("driver"), std::process::id().to_string()).unwrap();
    check(root, &target);
}

fn check(root: &Path, target: &Path) {
    let discovery = Discovery::default();
    let catalog = discovery.scan_roots(&[root.to_owned()]).unwrap();
    let id = catalog.entries().next().unwrap().id.clone();
    let dispatch = |op| discovery.dispatch(&id, op, false, || true);
    let unknown = AppId("package:ZackigMissing_123!App".into());
    assert_eq!(
        discovery.dispatch(&unknown, AppAction::Open, false, || true),
        Err(ActionError::Unavailable)
    );
    let moved = root.join("Moved");
    fs::rename(target, &moved).unwrap();
    assert_eq!(dispatch(AppAction::Open), Err(ActionError::Unavailable));
    fs::rename(moved, target).unwrap();
    assert_eq!(
        discovery.dispatch(&id, AppAction::Open, false, || false),
        Err(ActionError::Unavailable)
    );
    let count = || {
        root.read_dir()
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("ready-"))
            .count()
    };
    assert_eq!(dispatch(AppAction::Open).unwrap().id, id);
    assert!(wait(|| count() == 1), "witness did not take focus");
    assert_eq!(dispatch(AppAction::Open).unwrap().id, id);
    fs::write(root.join("minimize"), "").unwrap();
    assert!(wait(|| root.join("away").exists()), "minimize both windows");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(dispatch(AppAction::Open).unwrap().id, id);
    let restored = wait(|| root.join("back").exists());
    println!("Two windows, reopen after minimization took focus: {restored}");
    #[cfg(windows)]
    assert!(restored);
    assert_eq!(count(), 1);
    fs::remove_file(root.join("minimize")).unwrap();
    assert_eq!(dispatch(AppAction::New).unwrap().action, AppAction::New);
    assert!(wait(|| count() == 2), "second instance");
    fs::write(root.join("quit"), "").unwrap();
    assert!(wait(|| count() == 0));
    std::thread::sleep(Duration::from_millis(500));
    println!("Native action witness passed");
}
