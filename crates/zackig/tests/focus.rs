//! Opt-in desktop test. A custom harness keeps AppKit on each child's main thread.
//! Only the test executable knows how to accept probe commands.
mod fixtures;
use global_hotkey::{
    GlobalHotKeyManager,
    hotkey::{Code, HotKey, Modifiers},
};
use gpui_kit::{AppContext, Bounds, WindowBounds, WindowOptions, component::ActiveTheme, px, size};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use zackig::{Panel, start};
use zackig_platform::{Desktop, Instance, NativeDesktop};

#[derive(Clone, Copy)]
enum Key {
    Escape,
    V,
    I,
    Right,
    Tab,
    Enter,
}
use Key::*;

fn chord() -> HotKey {
    HotKey::new(
        Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT),
        Code::KeyJ,
    )
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("resident" | "conflict" | "a" | "b")
            if std::env::var_os("ZACKIG_FOCUS_CHILD").is_some() =>
        {
            child()
        }
        _ if std::env::args().any(|a| a == "--ignored") => exercise(),
        _ => {}
    }
}

fn child() {
    let role = std::env::args().nth(1).unwrap();
    let resident = matches!(role.as_str(), "resident" | "conflict");
    #[cfg(windows)]
    if role == "conflict" {
        // Wait until the foreground witness can grant this exact process.
        println!("waiting");
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "start");
    }
    let guard = resident.then(|| {
        Instance::acquire(&std::env::current_dir().unwrap())
            .unwrap()
            .unwrap_or_else(|| std::process::exit(2))
    });
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let task = if let Some(guard) = guard {
            let file=zackig::ConfigFile::create(&std::env::current_dir().unwrap()).unwrap();
            assert_eq!(file.read().unwrap().hotkey.key, Code::KeyJ);
            start(cx, guard, file)
        } else {
            let mut bounds = Bounds::centered(None, size(px(260.), px(110.)), cx);
            bounds.origin.y += if role == "a" { px(-155.) } else { px(155.) };
            bounds.origin.x += if role == "a" { px(-300.) } else { px(300.) };
            gpui_kit::open_window(WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                ..Default::default()
            }, cx, |window, cx| cx.new(|cx| Panel::new(window, cx)))
        };
        let (tx, rx) = async_channel::unbounded();
        thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if tx.send_blocking(line).is_err() { break; }
            }
        });
        cx.spawn(async move |cx| {
            let (handle, panel) = task.await.unwrap();
            let copies = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            cx.update(|cx| handle.update(cx, |_, _, cx| {
                if resident {
                    let copies = copies.clone();
                    panel.update(cx, |panel, cx| {
                        panel.set_copy_handler(move |text| {
                            copies.borrow_mut().push(text.to_owned());
                            Ok(())
                        });
                        panel.set_catalog(fixtures::catalog(), cx);
                    });
                }
                assert_eq!(panel.read(cx).shortcut_registered(), role == "resident", "Unexpected test shortcut registration");
                println!("ready");
            }).unwrap());
            while let Ok(cmd) = rx.recv().await {
                cx.update(|cx| handle.update(cx, |_, window, cx| {
                    let desktop = NativeDesktop::new(window).unwrap();
                    match cmd.as_str() {
                        "status" => println!("status {} {} {}", desktop.visible(), desktop.key(), match panel.read(cx).query().as_str() {
                            "" => "empty", "v" => "first", "vi" => "continued", "i" => "replaced",
                            "1 / 3" => "third",
                            "0,3333333333" if panel.read(cx).editor().read(cx).selected_range() == (12..12) => "rounded-end",
                            "0,3333333333" => "rounded-selected", "0,3333333333 * 3" => "triple",
                            "12,5 kg" => "decimal", "12,5 kg+" => "incomplete", "ans / 2" => "answer", _ => "other",
                        }),
                        "third" | "triple" | "decimal" | "incomplete" | "answer" if resident => {
                            assert!(desktop.key());
                            // One atomic selection replacement, using a local paste
                            // payload so this process never touches a system clipboard.
                            let text = match cmd.as_str() {
                                "third" => "1 / 3",
                                "triple" => " * 3",
                                "decimal" => "12,5 kg",
                                "incomplete" => "+",
                                "answer" => "ans / 2",
                                _ => unreachable!(),
                            };
                            panel.read(cx).editor().update(cx, |field,cx| field.replace(text,window,cx));
                        }
                        "formatted" if resident => {
                            assert!(desktop.key());
                            window.dispatch_keystroke(gpui_kit::Keystroke::parse("shift-enter").unwrap(), cx);
                        }
                        "copies" if resident => {
                            assert!(copies.borrow().iter().map(String::as_str).eq(["1","12,5 kg","6,25"]));
                            println!("copies verified");
                        }
                        "settings" if resident => {
                            let panel=panel.read(cx);
                            println!("settings {:?} {:?} {} {}",cx.theme().mode,panel.display(),panel.shortcut_registered(),panel.config_error().map_or(0,|e|e.line));
                        }
                        "geometry" if resident => {
                            native::check_size(window, if panel.read(cx).query().is_empty() {72} else {424});
                            let area = desktop.work_area(zackig_core::Display::Primary, None);
                            println!("sized {} {}", cx.displays().len(), area.scale);
                        }
                        "activate" if !resident => { cx.activate(true); window.activate_window(); }
                        #[cfg(target_os = "macos")]
                        "raise" if !resident => native::raise(window),
                        #[cfg(windows)]
                        "click" if role == "conflict" => native::click(window),
                        "click" if !resident => native::click(window),
                        "toggle" => {
                            assert!(desktop.key());
                            native::toggle(std::process::id());
                            println!("toggled");
                        }
                        #[cfg(windows)]
                        grant if !resident && grant.starts_with("grant ") => {
                            assert!(desktop.key());
                            let pid = grant[6..].parse().unwrap();
                            // SAFETY: the foreground witness grants only our disposable launcher.
                            unsafe { assert_ne!(windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid), 0); }
                            println!("granted");
                        }
                        _ => panic!("Unexpected command"),
                    }
                }).unwrap());
            }
            cx.update(|cx| cx.quit());
        }).detach();
    });
}

struct Probe {
    child: Child,
    replies: mpsc::Receiver<String>,
}
impl Probe {
    fn spawn(role: &str, dir: &std::path::Path) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .env("ZACKIG_FOCUS_CHILD", "1")
            .current_dir(dir)
            .arg(role)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, replies) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self { child, replies }
    }
    fn ready(role: &str, dir: &std::path::Path) -> Self {
        let p = Self::spawn(role, dir);
        assert_eq!(p.reply(), "ready");
        p
    }
    fn reply(&self) -> String {
        self.replies.recv_timeout(Duration::from_secs(12)).unwrap()
    }
    fn send(&mut self, cmd: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{cmd}").unwrap();
    }
    fn expect(&mut self, status: &str) {
        let start = Instant::now();
        loop {
            self.send("status");
            let actual = self.reply();
            if actual.starts_with(status) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "wanted {status}, received {actual}"
            );
            thread::sleep(Duration::from_millis(25));
        }
    }
    fn settings(&mut self, expected: &str) {
        let start = Instant::now();
        loop {
            self.send("settings");
            let reply = self.reply();
            if reply == format!("settings {expected}") {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "Expected {expected}, received {reply}"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }
    fn check_size(&mut self) {
        self.send("geometry");
        let reply = self.reply();
        assert!(reply.starts_with("sized "));
        println!("Client size passed (displays, scale): {}", &reply[6..]);
    }
    #[cfg(windows)]
    fn grant(&mut self, pid: u32) {
        self.expect(FRONT);
        self.send(&format!("grant {pid}"));
        assert_eq!(self.reply(), "granted");
    }
    fn toggle(&mut self) {
        self.expect(FRONT);
        self.send("toggle");
        assert_eq!(self.reply(), "toggled");
        thread::sleep(Duration::from_millis(45));
    }
    #[cfg(windows)]
    fn expect_manual_recovery(&mut self, witness: &mut Probe) {
        // Foreground policy may deny the request. The actual panel must
        // remain visible and accept a guarded user click.
        self.expect("status true ");
        self.check_size();
        self.send("status");
        if self.reply().starts_with("status true false") {
            println!("Foreground denied, checking click recovery");
            witness.expect(FRONT);
            self.send("click");
        }
        self.expect(FRONT);
        native::key(self.child.id(), V);
        self.expect("status true true first");
        native::key(self.child.id(), Escape);
        self.expect(HIDDEN);
        witness.expect(FRONT);
    }
    fn quit(&mut self, code: i32) {
        self.child.stdin.take();
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(code));
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(25));
        }
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const FRONT: &str = "status true true";
const HIDDEN: &str = "status false false";

fn calculator(panel: &mut Probe, witness: &mut Probe) {
    let pid = panel.child.id();
    let paste = |panel: &mut Probe, label: &str| {
        panel.send(label);
        panel.expect(&format!("{FRONT} {label}"));
        // Allow a frame for the asynchronous preview and its key handlers.
        thread::sleep(Duration::from_millis(180));
    };
    paste(panel, "third");
    native::key(pid, Tab);
    panel.expect("status true true rounded-end");
    native::key(pid, Escape);
    panel.expect(HIDDEN);
    witness.expect(FRONT);
    witness.toggle();
    panel.expect("status true true rounded-selected");
    native::key(pid, Right);
    panel.expect("status true true rounded-end");
    paste(panel, "triple");
    native::key(pid, Enter);
    panel.expect("status false false empty");
    witness.expect(FRONT);
    witness.toggle();
    panel.expect("status true true empty");
    paste(panel, "decimal");
    panel.send("incomplete");
    panel.expect("status true true incomplete");
    native::key(pid, Enter);
    thread::sleep(Duration::from_millis(150));
    panel.expect("status true true incomplete");
    native::key(pid, Escape);
    panel.expect(HIDDEN);
    witness.expect(FRONT);
    witness.toggle();
    panel.expect("status true true incomplete");
    paste(panel, "decimal");
    panel.send("formatted");
    panel.expect("status false false empty");
    witness.expect(FRONT);
    witness.toggle();
    panel.expect("status true true empty");
    paste(panel, "answer");
    native::key(pid, Enter);
    panel.expect("status false false empty");
    witness.expect(FRONT);
    panel.send("copies");
    assert_eq!(panel.reply(), "copies verified");
    println!(
        "Passed calculator Tab, Right, selection replacement, localized paste payloads, stale rejection, both copy modes, ans and focus restoration with isolated clipboard"
    );
}

fn exercise() {
    #[cfg(target_os = "macos")]
    native::preflight();
    let profile = tempfile::tempdir().unwrap();
    let dir = profile.path();
    let replace = |key, theme, display| {
        let tmp = dir.join("replacement.toml");
        std::fs::write(&tmp,format!("[general]\nhotkey='Ctrl+Alt+Shift+{key}'\n[appearance]\ntheme='{theme}'\n[window]\ndisplay='{display}'\n[calculator]\noutput_locale='de-DE'\nclipboard_locale='de-DE'")).unwrap();
        std::fs::rename(tmp, dir.join("config.toml")).unwrap();
    };
    replace("J", "light", "primary");
    let mut panel = Probe::ready("resident", dir);
    panel.settings("Light Primary true 0");
    Probe::spawn("resident", dir).quit(2);
    let pid = panel.child.id();
    let mut b = Probe::ready("b", dir);
    let mut a = Probe::ready("a", dir);
    a.send("activate");
    a.expect(FRONT);
    panel.expect(HIDDEN);
    #[cfg(windows)]
    a.grant(pid);
    a.toggle();
    panel.expect(FRONT);
    panel.check_size();
    if std::env::args().any(|arg| arg == "calculator") {
        calculator(&mut panel, &mut a);
        panel.quit(0);
        return;
    }
    native::key(pid, V);
    panel.expect("status true true first");
    panel.check_size();
    native::key(pid, Escape);
    panel.expect(HIDDEN);
    a.expect(FRONT);
    // All subsequent Windows activations must work without the test grant.
    a.toggle();
    panel.expect("status true true first");
    native::key(pid, Right);
    native::key(pid, I);
    panel.expect("status true true continued");
    panel.toggle();
    panel.expect(HIDDEN);
    a.toggle();
    panel.expect("status true true continued");
    native::key(pid, I);
    panel.expect("status true true replaced");
    #[cfg(target_os = "macos")]
    {
        b.send("raise");
        thread::sleep(Duration::from_millis(150));
        panel.expect(FRONT);
    }
    b.send("click");
    b.expect(FRONT);
    panel.expect(HIDDEN);
    for _ in 0..3 {
        b.toggle();
        panel.expect(FRONT);
        native::key(pid, Escape);
        panel.expect(HIDDEN);
        b.expect(FRONT);
    }
    println!("Checking hidden field expiry");
    thread::sleep(Duration::from_secs(29));
    panel.expect("status false false replaced");
    panel.expect("status false false empty");
    // Re-establish the foreground witness after the long idle interval.
    b.send("activate");
    b.expect(FRONT);
    b.toggle();
    panel.expect("status true true empty");
    native::key(pid, V);
    panel.expect("status true true first");
    native::key(pid, Escape);
    panel.expect(HIDDEN);
    println!("Checking atomic rename, occupied hotkey and live correction");
    let manager = GlobalHotKeyManager::new().unwrap();
    let alternate = HotKey::new(Some(chord().mods), Code::KeyK);
    manager.register(alternate).unwrap();
    replace("K", "dark", "cursor");
    panel.settings("Light Primary true 2");
    b.toggle();
    panel.expect(FRONT);
    native::key(pid, Escape);
    panel.expect(HIDDEN);
    manager.unregister(alternate).unwrap();
    replace("K", "dark", "cursor");
    panel.settings("Dark Cursor true 0");
    manager.register(chord()).unwrap();
    manager.unregister(chord()).unwrap();
    replace("J", "dark", "focused");
    panel.settings("Dark Focused true 0");
    manager.register(alternate).unwrap();
    manager.unregister(alternate).unwrap();
    b.toggle();
    panel.expect(FRONT);
    panel.check_size();
    native::key(pid, Escape);
    panel.expect(HIDDEN);
    panel.quit(0);
    manager.register(chord()).unwrap();
    #[cfg(windows)]
    let mut conflict = {
        b.expect(FRONT);
        let mut probe = Probe::spawn("conflict", dir);
        assert_eq!(probe.reply(), "waiting");
        b.grant(probe.child.id());
        probe.send("start");
        assert_eq!(probe.reply(), "ready");
        probe
    };
    #[cfg(target_os = "macos")]
    let mut conflict = Probe::ready("conflict", dir);
    println!("Checking first manual open");
    conflict.expect(FRONT);
    conflict.check_size();
    native::key(conflict.child.id(), Escape);
    conflict.expect(HIDDEN);
    println!("Checking second manual open");
    Probe::spawn("resident", dir).quit(2);
    #[cfg(target_os = "macos")]
    conflict.expect(FRONT);
    #[cfg(windows)]
    conflict.expect_manual_recovery(&mut b);
    replace("K", "light", "cursor");
    conflict.settings("Light Cursor true 0");
    conflict.quit(0);
    manager.register(alternate).unwrap();
    manager.unregister(alternate).unwrap();
    #[cfg(windows)]
    replace("J", "dark", "focused");
    #[cfg(windows)]
    {
        println!("Checking ungranted cold conflict");
        b.expect(FRONT);
        let mut ungranted = Probe::spawn("conflict", dir);
        assert_eq!(ungranted.reply(), "waiting");
        ungranted.send("start");
        assert_eq!(ungranted.reply(), "ready");
        ungranted.expect_manual_recovery(&mut b);
        ungranted.quit(0);
    }
    manager.unregister(chord()).unwrap();
    println!(
        "Passed first edit, replacement, Right, hidden expiry, Escape, toggle, outside click, three repeats, duplicate rejection, unregistration and conflict recovery"
    );
}

#[cfg(target_os = "macos")]
mod native {
    use core_graphics::{display::CGDisplay, event::*, event_source::*, geometry::CGPoint};
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSView, NSWindow, NSWorkspace};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub fn preflight() {
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGPreflightPostEventAccess() -> bool;
        }
        // SAFETY: this only checks existing event-posting privileges.
        assert!(
            unsafe { CGPreflightPostEventAccess() },
            "Event posting unavailable"
        );
    }
    fn source() -> CGEventSource {
        CGEventSource::new(CGEventSourceStateID::Private).unwrap()
    }

    pub fn toggle(pid: u32) {
        let front = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .unwrap();
        assert_eq!(front.processIdentifier(), pid as i32);
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(source(), 38, down).unwrap();
            event.set_flags(
                CGEventFlags::CGEventFlagControl
                    | CGEventFlags::CGEventFlagAlternate
                    | CGEventFlags::CGEventFlagShift,
            );
            event.post(CGEventTapLocation::HID);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub fn key(pid: u32, key: super::Key) {
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(
                source(),
                match key {
                    super::Escape => 53,
                    super::V => 9,
                    super::I => 34,
                    super::Right => 124,
                    super::Tab => 48,
                    super::Enter => 36,
                },
                down,
            )
            .unwrap();
            event.set_flags(CGEventFlags::empty());
            event.post_to_pid(pid as i32);
        }
    }

    pub fn check_size(window: &gpui_kit::Window, height: i32) {
        let w = witness(window);
        let size = w.contentView().unwrap().bounds().size;
        assert_eq!((size.width, size.height), (600., height as f64));
    }

    pub fn raise(window: &gpui_kit::Window) {
        let w = witness(window);
        w.setLevel(3);
        w.orderFrontRegardless();
    }

    fn witness(window: &gpui_kit::Window) -> objc2::rc::Retained<NSWindow> {
        let RawWindowHandle::AppKit(raw) = HasWindowHandle::window_handle(window).unwrap().as_raw()
        else {
            unreachable!()
        };
        // SAFETY: GPUI owns the view during this main-thread callback.
        unsafe { raw.ns_view.cast::<NSView>().as_ref() }
            .window()
            .unwrap()
    }

    pub fn click(window: &gpui_kit::Window) {
        let w = witness(window);
        let mut p = w.frame().origin;
        p.x += 45.;
        p.y += 45.;
        let mtm = MainThreadMarker::new().unwrap();
        assert_eq!(
            NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(p, 0, mtm),
            w.windowNumber()
        );
        let at = CGPoint::new(p.x, CGDisplay::main().bounds().size.height - p.y);
        for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
            CGEvent::new_mouse_event(source(), kind, at, CGMouseButton::Left)
                .unwrap()
                .post(CGEventTapLocation::HID);
        }
    }
}

#[cfg(windows)]
mod native {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    };

    pub fn check_size(window: &gpui_kit::Window, height: i32) {
        let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window).unwrap().as_raw()
        else {
            unreachable!()
        };
        let hwnd = raw.hwnd.get() as HWND;
        // SAFETY: GPUI owns this live window on the current thread.
        unsafe {
            let mut r = RECT::default();
            assert_ne!(GetClientRect(hwnd, &mut r), 0);
            let scale = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd) as f64 / 96.;
            assert_eq!(
                (r.right, r.bottom),
                (
                    (600. * scale).round() as i32,
                    (height as f64 * scale).round() as i32
                )
            );
        }
    }

    fn foreground(pid: u32) -> HWND {
        // SAFETY: only query the foreground handle and verify its process.
        unsafe {
            let w = GetForegroundWindow();
            let mut actual = 0;
            GetWindowThreadProcessId(w, &mut actual);
            assert_eq!(actual, pid);
            w
        }
    }
    pub fn toggle(pid: u32) {
        foreground(pid);
        let keys = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_J];
        let mut events = Vec::new();
        for key in keys.into_iter().chain(keys.into_iter().rev()) {
            events.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        dwFlags: if events.len() >= 4 {
                            KEYEVENTF_KEYUP
                        } else {
                            0
                        },
                        ..Default::default()
                    },
                },
            });
        }
        // SAFETY: the single batch contains only the registered test chord.
        unsafe {
            assert_eq!(SendInput(8, events.as_ptr(), size_of::<INPUT>() as i32), 8);
        }
    }

    pub fn key(pid: u32, key: super::Key) {
        let hwnd = foreground(pid);
        let key = match key {
            super::Escape => VK_ESCAPE,
            super::V => VK_V,
            super::I => VK_I,
            super::Right => VK_RIGHT,
            super::Tab => VK_TAB,
            super::Enter => VK_RETURN,
        };
        // SAFETY: address the verified launcher directly. No global typing.
        unsafe {
            assert_ne!(PostMessageW(hwnd, WM_KEYDOWN, key as usize, 1), 0);
            assert_ne!(
                PostMessageW(hwnd, WM_KEYUP, key as usize, 0xc0000001u32 as isize),
                0
            );
        }
    }

    pub fn click(window: &gpui_kit::Window) {
        let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window).unwrap().as_raw()
        else {
            unreachable!()
        };
        let hwnd = raw.hwnd.get() as HWND;
        // SAFETY: send a click only over this witness's unobscured client area.
        unsafe {
            let mut r = RECT::default();
            assert_ne!(GetWindowRect(hwnd, &mut r), 0);
            let at = POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            };
            assert_eq!(WindowFromPoint(at), hwnd);
            assert_ne!(SetCursorPos(at.x, at.y), 0);
            let events = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flags| INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
            assert_eq!(SendInput(2, events.as_ptr(), size_of::<INPUT>() as i32), 2);
        }
    }
}
