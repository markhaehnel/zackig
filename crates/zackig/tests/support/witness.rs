use gpui_kit::{AppContext, WindowOptions};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zackig_platform::{Desktop, NativeDesktop};

pub fn portable(root: &Path, exe: PathBuf) -> PathBuf {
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
    target
}
pub fn witness(root: PathBuf) {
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
                        if (one || two) && root.join("driver").exists() {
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

#[cfg(windows)]
pub mod win {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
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
}
