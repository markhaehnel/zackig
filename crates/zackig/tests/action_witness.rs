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
    } else if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--cold-restart")
    {
        let root = PathBuf::from(std::env::var_os("ZACKIG_WITNESS_ROOT").unwrap());
        cold_restart(root);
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
                #[cfg(windows)]
                let mut preferred = None;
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
                        #[cfg(windows)]
                        if preferred.is_none() && (one || two) && root.join("record").exists() {
                            preferred = Some(two);
                            fs::write(root.join("recorded"), "").unwrap();
                        }
                        if !minimized && root.join("minimize").exists() {
                            #[cfg(windows)]
                            {
                                let (recent, other) = if preferred.unwrap() { (last, first) } else { (first, last) };
                                recent.update(cx, |_, w, _| win::minimize(w)).unwrap();
                                other.update(cx, |_, w, _| win::check_visible(w)).unwrap();
                            }
                            #[cfg(target_os = "macos")]
                            for h in [first, last] {
                                h.update(cx, |_, w, _| w.minimize_window()).unwrap();
                            }
                            minimized = true;
                        }
                        if minimized {
                            if !one && !two {
                                let _ = fs::write(root.join("away"), "");
                            } else if root.join("away").exists() {
                                #[cfg(windows)]
                                {
                                    assert_eq!(preferred, Some(two), "restored wrong sibling");
                                    let recent = if two { last } else { first };
                                    recent.update(cx, |_, w, _| win::check_visible(w)).unwrap();
                                }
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
        #[cfg(windows)]
        win::pump();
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
    #[cfg(windows)]
    let _tracker = zackig_platform::ForegroundTracker::install();
    let discovery = Discovery::default();
    let catalog = discovery.scan_roots(&[root.to_owned()]).unwrap();
    let id = catalog.entries().next().unwrap().id.clone();
    let dispatch = |op| discovery.dispatch(&id, op, false, |_| true);
    let unknown = AppId("package:ZackigMissing_123!App".into());
    assert_eq!(
        discovery.dispatch(&unknown, AppAction::Open, false, |_| true),
        Err(ActionError::Unavailable)
    );
    let moved = root.join("Moved");
    fs::rename(target, &moved).unwrap();
    assert_eq!(dispatch(AppAction::Open), Err(ActionError::Unavailable));
    fs::rename(moved, target).unwrap();
    assert_eq!(
        discovery.dispatch(&id, AppAction::Open, false, |_| false),
        Err(ActionError::Unavailable)
    );
    let count = || {
        root.read_dir()
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("ready-"))
            .count()
    };
    let profile = tempfile::tempdir().unwrap();
    let data = profile.path().join("data");
    let cache_dir = profile.path().join("cache");
    let cache = zackig::AppCache::new(cache_dir.clone());
    let roots = [root.to_owned()];
    let mut index = zackig::Index::open(&data);
    cache.save(&roots, &catalog);
    index.publish(1, catalog);
    index.record("zack", dispatch(AppAction::Open), 1).unwrap();
    assert!(wait(|| count() == 1), "witness did not take focus");
    index.record("zack", dispatch(AppAction::Open), 2).unwrap();
    assert_eq!(index.search.learning().favorite("zack"), Some(&id));
    index.shutdown();
    #[cfg(windows)]
    let _driver = {
        fs::write(root.join("record"), "").unwrap();
        assert!(wait(|| root.join("recorded").exists()));
        win::pump();
        win::Driver::activate()
    };
    fs::write(root.join("minimize"), "").unwrap();
    assert!(wait(|| root.join("away").exists()), "minimize witness");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(dispatch(AppAction::Open).unwrap().id, id);
    let restored = wait(|| root.join("back").exists());
    println!("Two windows, reopen after minimization took focus: {restored}");
    #[cfg(windows)]
    assert!(restored);
    assert_eq!(count(), 1);
    fs::remove_file(root.join("minimize")).unwrap();
    #[cfg(windows)]
    fs::remove_file(root.join("record")).unwrap();
    assert_eq!(dispatch(AppAction::New).unwrap().action, AppAction::New);
    assert!(wait(|| count() == 2), "second instance");
    fs::write(root.join("quit"), "").unwrap();
    assert!(wait(|| count() == 0));
    std::thread::sleep(Duration::from_millis(500));
    fs::remove_dir_all(cache_dir).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--cold-restart")
        .current_dir(profile.path())
        .env("ZACKIG_WITNESS_ROOT", root)
        .status()
        .unwrap();
    assert!(child.success());
    assert!(cache.preview(&roots).is_some());
    println!("Native action witness passed including separate-process cold restart and exclusion");
}

fn cold_restart(root: PathBuf) {
    let roots = [root];
    let cache = zackig::AppCache::new(PathBuf::from("cache"));
    let mut restarted = zackig::Index::open(Path::new("data"));
    assert!(cache.preview(&roots).is_none());
    let scanned = Discovery::default().scan_roots(&roots).unwrap();
    let id = scanned.entries().next().unwrap().id.clone();
    cache.save(&roots, &scanned);
    restarted.publish(1, scanned);
    assert_eq!(restarted.search.learning().favorite("zack"), Some(&id));
    assert_eq!(restarted.search.rank("zack", 3), [id.clone()]);
    let mut excluded = zackig_core::Config::default();
    excluded.exclude.push(id.0);
    restarted.search.configure(&excluded);
    assert!(restarted.search.rank("zack", 3).is_empty());
    assert!(cache.preview(&roots).is_some());
    restarted.shutdown();
}

#[cfg(windows)]
mod win {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
        w,
    };

    fn hwnd(window: &gpui_kit::Window) -> HWND {
        let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window).unwrap().as_raw()
        else {
            unreachable!()
        };
        raw.hwnd.get() as HWND
    }

    pub fn minimize(window: &gpui_kit::Window) {
        // SAFETY: minimize our own window without activating its sibling.
        unsafe {
            ShowWindow(hwnd(window), SW_SHOWMINNOACTIVE);
            assert_ne!(IsIconic(hwnd(window)), 0);
        }
    }

    pub fn check_visible(window: &gpui_kit::Window) {
        unsafe {
            assert_ne!(IsWindowVisible(hwnd(window)), 0);
            assert_eq!(IsIconic(hwnd(window)), 0);
        }
    }

    // The test driver stands in for Zackig, keeping the other witness
    // window visible but inactive while the last active one is minimized.
    pub struct Driver(HWND);
    impl Driver {
        pub fn activate() -> Self {
            unsafe {
                let hwnd = CreateWindowExW(
                    0,
                    w!("STATIC"),
                    null(),
                    WS_VISIBLE | WS_POPUP,
                    30,
                    30,
                    50,
                    50,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                );
                assert!(!hwnd.is_null());
                SetForegroundWindow(hwnd);
                assert_eq!(GetForegroundWindow(), hwnd);
                Self(hwnd)
            }
        }
    }
    impl Drop for Driver {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }

    pub fn pump() {
        // Deliver out-of-context foreground events to our installing thread.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
    }
}
