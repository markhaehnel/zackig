//! Opt-in desktop test. A custom harness keeps AppKit on each child's main thread.
//! Only the test executable knows how to accept probe commands.
#[path = "../fixtures/mod.rs"]
mod fixtures;
use global_hotkey::{
    GlobalHotKeyManager,
    hotkey::{Code, HotKey, Modifiers},
};
use gpui::EntityInputHandler;
use gpui_kit::{AppContext, Bounds, WindowBounds, WindowOptions, component::ActiveTheme, px, size};
use std::path::Path;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use zackig::{Panel, start};
use zackig_core::{ActionError, Row};
use zackig_platform::{Desktop, Instance, NativeDesktop};

#[derive(Clone, Copy)]
#[allow(dead_code)] // Individual harnesses use different subsets.
pub enum Key {
    Escape,
    V,
    I,
    S,
    U,
    A,
    L,
    Backspace,
    Right,
    Tab,
    Enter,
    Down,
}
use Key::*;

fn chord() -> HotKey {
    HotKey::new(
        Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT),
        Code::KeyJ,
    )
}

pub fn driver(run: impl FnOnce()) {
    match std::env::args().nth(1).as_deref() {
        Some("resident" | "conflict" | "a" | "b")
            if std::env::var_os("ZACKIG_FOCUS_CHILD").is_some() =>
        {
            child()
        }
        _ if std::env::args().any(|a| a == "--ignored") => run(),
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
            let deny=std::rc::Rc::new(std::cell::Cell::new(false));
            let copies = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            cx.update(|cx| handle.update(cx, |_, _, cx| {
                if resident {
                    let copies = copies.clone();
                    let deny=deny.clone();
                    panel.update(cx, |panel, cx| {
                        panel.set_copy_handler(move |text| {
                            if deny.replace(false){return Err(zackig_platform::ClipboardError);}
                            copies.borrow_mut().push(text.to_owned());
                            Ok(())
                        });
                        panel.set_catalog(fixtures::catalog(), cx);
                    });
                }
                assert_eq!(panel.read(cx).shortcut_registered(), role == "resident", "Unexpected test shortcut registration");
                println!("ready");
            }).unwrap());
            let mut observer = None;
            while let Ok(cmd) = rx.recv().await {
                cx.update(|cx| handle.update(cx, |_, window, cx| {
                    let desktop = NativeDesktop::new(window).unwrap();
                    match cmd.as_str() {
                        "monitor" if resident => {
                            use gpui_kit::component::input::InputEditsEvent;
                            let editor = panel.read(cx).editor();
                            let panel = panel.clone();
                            let mut step = 0;
                            observer = Some(cx.subscribe(&editor, move |editor, _: &InputEditsEvent, cx| {
                                let n = match step { 0 => 1, 1 => 0, _ => 6 - (((step - 2) % 12 + 1) as usize).abs_diff(6) };
                                step += 1;
                                let expected = &"visual"[..n];
                                assert!(editor.read(cx).value().as_ref() == expected && panel.read(cx).query() == expected, "Unexpected editor transition");
                                println!("edit {step}");
                            }));
                            // The pinned macOS GPUI backend uses Metal and exposes no GpuSpecs.
                            #[cfg(target_os = "macos")]
                            println!("Metal");
                            #[cfg(windows)]
                            {
                                let gpu = window.gpu_specs().expect("missing adapter");
                                assert!(!gpu.is_software_emulated);
                                println!("D3D11 {}",gpu.device_name);
                            }
                        }
                        "stop" if resident => {
                            assert!(observer.take().is_some());
                            println!("stopped");
                        }
                        "resources" if resident => native::resources(),
                        "frame" if resident => {
                            assert!(desktop.key());
                            // A callback runs before drawing. Wait through a full
                            // draw so key handlers capture the current query ID.
                            window.on_next_frame(|window,_|{
                                window.on_next_frame(|_,_|println!("frame"));
                            });
                        }
                        "snapshot" => {
                            let panel=panel.read(cx);
                            let (index,kind)=panel.selected_row().map_or(("-".to_owned(),"none"),|(index,row)| {
                                let kind=match row {
                                    Row::App(_)=>"app",
                                    Row::Calculation(_)=>"calculation",
                                    Row::Error(_)=>"error",
                                };
                                (index.to_string(),kind)
                            });
                            let key=desktop.key();
                            let pid=native::front_pid();
                            println!("snapshot {pid} {key} {index} {kind}");
                        }
                        #[cfg(target_os = "macos")]
                        "main-window" if !resident => println!("main-window {}", native::is_main(window)),
                        #[cfg(target_os = "macos")]
                        command if command.starts_with("system-key ") => {
                            let (_, args) = command.split_once(' ').unwrap();
                            let (witness, key) = args.split_once(' ').unwrap();
                            assert_eq!(native::front_pid(), witness.parse::<u32>().unwrap());
                            assert!(desktop.key());
                            native::system_key(match key {
                                "first" if resident => V,
                                "escape" if resident => Escape,
                                "returned" if !resident => I,
                                _ => panic!("Unexpected system key"),
                            });
                        }
                        "disposable" if resident => {
                            assert!(desktop.key());
                            let discovery=panel.read(cx).discovery().unwrap();
                            let catalog=discovery.scan_roots(&[std::env::current_dir().unwrap().join("portable")]).unwrap();
                            assert_eq!(catalog.entries().count(),1);
                            panel.update(cx,|p,cx|p.set_catalog(catalog,cx));
                            panel.read(cx).editor().update(cx,|field,cx|{
                                field.select_all(window,cx);
                                field.replace("zackigactionprobe",window,cx);
                            });
                        }
                        "unavailable" if resident => {
                            println!("unavailable {}",matches!(panel.read(cx).action_error(), Some(ActionError::Unavailable)));
                        }
                        "deny" if resident => {
                            deny.set(true);
                            println!("denying");
                        }
                        "denied" if resident => {
                            println!("denied {}",matches!(panel.read(cx).action_error(), Some(ActionError::Clipboard)));
                        }
                        "compose" if resident => {
                            assert!(desktop.key());
                            panel.read(cx).editor().update(cx,|field,cx|{
                                field.select_all(window,cx);
                                field.replace_and_mark_text_in_range(None,"仮",Some(1..1),window,cx);
                                assert!(field.is_composing());
                            });
                        }
                        "commit" if resident => {
                            assert!(desktop.key());
                            assert!(copies.borrow().is_empty());
                            panel.read(cx).editor().update(cx,|field,cx|{
                                // Enter can finish preedit. Also test an explicit
                                // IME replacement of a fresh marked range.
                                field.select_all(window,cx);
                                field.replace_and_mark_text_in_range(None,"仮",Some(1..1),window,cx);
                                assert!(field.is_composing());
                                field.replace_text_in_range(None,"確",window,cx);
                                assert!(!field.is_composing());
                            });
                        }
                        "status" => {
                            let editor=panel.read(cx).editor();
                            let field=editor.read(cx);
                            if !desktop.visible() || !field.is_composing(){
                                assert!(field.value().as_ref()==panel.read(cx).query(),"session and editor diverged");
                            }
                            let key=desktop.key();
                            #[cfg(target_os = "macos")]
                            let key=key && (resident || native::front_pid()==std::process::id());
                            #[cfg(windows)]
                            let key=key && native::front_pid()==std::process::id();
                            // A foreground transition can precede the last key-up
                            // in the global shortcut batch. Never post an edit into
                            // an input queue still translating the shortcut.
                            #[cfg(windows)]
                            if key && !native::chord_released() {
                                println!("status {} releasing", desktop.visible());
                                return;
                            }
                            println!("status {} {} {}", desktop.visible(), key, match panel.read(cx).query().as_str() {
                            "確" => "committed", "zackigactionprobe" => "target",
                            "" => "empty", "v" => "first", "vi" => "continued", "i" => "replaced",
                            "1 / 3" => "third",
                            "0,3333333333" if panel.read(cx).editor().read(cx).selected_range() == (12..12) => "rounded-end",
                            "0,3333333333" if field.selected_range()==(0..12) => "rounded-selected", "0,3333333333 * 3" => "triple",
                            "12,5 kg" => "decimal", "12,5 kg+" => "incomplete", "ans / 2" => "answer", _ => "other",
                        });}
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
                        #[cfg(target_os = "macos")]
                        "single-row" if resident => {
                            native::check_size(window, 131);
                            println!("single-row");
                        }
                        "geometry" if resident => {
                            let area = desktop.work_area(zackig_core::Display::Primary, None);
                            let rows = if panel.read(cx).query().is_empty() {0} else {8};
                            native::check_size(window, zackig_core::layout(area, rows).height as i32);
                            #[cfg(target_os = "macos")]
                            native::check_glass(window, cx.theme().is_dark());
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
                            #[cfg(target_os = "macos")]
                            native::toggle(native::front_pid());
                            #[cfg(windows)]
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

pub struct Probe {
    pub child: Child,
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
    pub fn ready(role: &str, dir: &std::path::Path) -> Self {
        let p = Self::spawn(role, dir);
        assert_eq!(p.reply(), "ready");
        p
    }
    pub fn reply(&self) -> String {
        self.replies.recv_timeout(Duration::from_secs(12)).unwrap()
    }
    pub fn send(&mut self, cmd: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{cmd}").unwrap();
    }
    #[track_caller]
    pub fn expect(&mut self, status: &str) {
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
    pub fn snapshot(&mut self) -> Snapshot {
        self.send("snapshot");
        let line = self.reply();
        let mut fields = line.split_whitespace();
        assert_eq!(fields.next(), Some("snapshot"));
        let foreground = fields.next().unwrap().parse().unwrap();
        let key = fields.next().unwrap().parse().unwrap();
        let selected = match fields.next().unwrap() {
            "-" => None,
            index => Some(index.parse().unwrap()),
        };
        let result = fields.next().unwrap().to_owned();
        Snapshot {
            foreground,
            key,
            selected,
            result,
        }
    }

    pub fn await_row(&mut self, kind: &str) {
        let start = Instant::now();
        loop {
            let state = self.snapshot();
            assert!(state.key);
            #[cfg(windows)]
            assert_eq!(state.foreground, self.child.id());
            if state.selected == Some(0) && state.result == kind {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "wanted {kind}, got {state:?}"
            );
            thread::sleep(Duration::from_millis(15));
        }
        self.frame();
    }

    pub fn frame(&mut self) {
        self.send("frame");
        assert_eq!(self.reply(), "frame");
    }

    pub fn expected_panel_foreground(&self, witness: &Probe) -> u32 {
        if cfg!(target_os = "macos") {
            witness.child.id()
        } else {
            self.child.id()
        }
    }

    #[cfg(target_os = "macos")]
    fn assert_main_window(&mut self) {
        self.send("main-window");
        assert_eq!(self.reply(), "main-window true");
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
    pub fn grant(&mut self, pid: u32) {
        self.expect(FRONT);
        self.send(&format!("grant {pid}"));
        assert_eq!(self.reply(), "granted");
    }
    #[track_caller]
    pub fn toggle(&mut self) {
        self.expect(FRONT);
        self.send("toggle");
        assert_eq!(self.reply(), "toggled");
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
    pub fn quit(&mut self, code: i32) {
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

pub const FRONT: &str = "status true true";
pub const HIDDEN: &str = "status false false";

pub fn calculator(panel: &mut Probe, witness: &mut Probe) {
    let pid = panel.child.id();
    let paste = |panel: &mut Probe, label: &str| {
        panel.send(label);
        panel.expect(&format!("{FRONT} {label}"));
        panel.await_row("calculation");
    };
    paste(panel, "third");
    #[cfg(target_os = "macos")]
    {
        panel.send("single-row");
        assert_eq!(panel.reply(), "single-row");
    }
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
    panel.frame();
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

pub struct Observation {
    pub original: u32,
    pub clicked: u32,
    pub after_escape: Snapshot,
    pub after_click: Snapshot,
    pub first_edit: Snapshot,
    pub shortcut_released: bool,
}

impl Observation {
    pub fn verify(self) {
        let exit = self;
        let original = exit.original;
        let clicked = exit.clicked;
        let after_escape = exit.after_escape;
        let after_click = exit.after_click;
        assert!(after_escape.key && after_click.key);
        assert_ne!(original, clicked);
        assert_eq!(after_escape.foreground, original);
        assert_eq!(after_click.foreground, clicked);
        assert!(exit.first_edit.key);
        assert_eq!(exit.first_edit.selected, Some(0));
        assert_eq!(exit.first_edit.result, "app");
        assert!(exit.shortcut_released);
    }
}

#[derive(Debug)]
pub struct Snapshot {
    pub foreground: u32,
    pub key: bool,
    pub selected: Option<usize>,
    pub result: String,
}

pub fn exercise(
    dir: &Path,
    calculator_only: bool,
    extra: impl FnOnce(&mut Probe, &mut Probe),
) -> Option<Observation> {
    #[cfg(target_os = "macos")]
    native::preflight();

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
    #[cfg(target_os = "macos")]
    a.assert_main_window();
    panel.expect(HIDDEN);
    #[cfg(windows)]
    a.grant(pid);
    a.toggle();
    panel.expect(FRONT);
    if calculator_only {
        panel.check_size();
        calculator(&mut panel, &mut a);
        panel.quit(0);
        a.quit(0);
        b.quit(0);
        return None;
    }
    #[cfg(target_os = "macos")]
    panel.send(&format!("system-key {} first", a.child.id()));
    #[cfg(windows)]
    native::key(pid, V);
    panel.expect("status true true first");
    let first_edit = panel.snapshot();
    assert_eq!(first_edit.foreground, panel.expected_panel_foreground(&a));
    #[cfg(target_os = "macos")]
    a.assert_main_window();
    panel.frame();
    native::key(pid, Down);
    let start = Instant::now();
    loop {
        let selection = panel.snapshot();
        if selection.key && selection.selected == Some(1) && selection.result == "app" {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "Down did not select the next app"
        );
        thread::sleep(Duration::from_millis(15));
    }
    panel.check_size();
    #[cfg(target_os = "macos")]
    panel.send(&format!("system-key {} escape", a.child.id()));
    #[cfg(windows)]
    native::key(pid, Escape);
    panel.expect(HIDDEN);
    a.expect(FRONT);
    #[cfg(target_os = "macos")]
    a.assert_main_window();
    #[cfg(target_os = "macos")]
    {
        a.send(&format!("system-key {} returned", a.child.id()));
        a.expect("status true true replaced");
    }
    let after_escape = a.snapshot();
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
    let after_click = b.snapshot();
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
    extra(&mut panel, &mut b);
    panel.quit(0);
    let shortcut_released = manager.register(chord()).is_ok();
    assert!(shortcut_released);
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
    let (original, clicked) = (a.child.id(), b.child.id());
    a.quit(0);
    b.quit(0);
    println!(
        "Passed first edit, replacement, Right, hidden expiry, Escape, toggle, outside click, three repeats, duplicate rejection, unregistration and conflict recovery"
    );
    Some(Observation {
        original,
        clicked,
        after_escape,
        after_click,
        first_edit,
        shortcut_released,
    })
}

#[cfg(target_os = "macos")]
pub mod native {
    use core_graphics::{display::CGDisplay, event::*, event_source::*, geometry::CGPoint};
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        NSGlassEffectView, NSView, NSWindow, NSWorkspace,
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub fn resources() {
        // SAFETY: the kernel fills the matching v2 layout and RUSAGE_SELF record.
        unsafe {
            let mut info: libc::rusage_info_v2 = std::mem::zeroed();
            let mut usage: libc::rusage = std::mem::zeroed();
            assert_eq!(
                libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, (&raw mut info).cast()),
                0
            );
            assert_eq!(libc::getrusage(libc::RUSAGE_SELF, &mut usage), 0);
            let seconds = |v: libc::timeval| v.tv_sec as f64 + v.tv_usec as f64 / 1e6;
            println!(
                "{} {}",
                seconds(usage.ru_utime) + seconds(usage.ru_stime),
                info.ri_phys_footprint
            );
        }
    }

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

    pub fn front_pid() -> u32 {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map_or(0, |app| app.processIdentifier() as u32)
    }

    pub fn toggle(pid: u32) {
        assert_eq!(front_pid(), pid);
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
        // The driver has no AppKit loop and NSWorkspace there can be stale.
        // Status checks run in the target. Posting is strictly PID-addressed.
        post_key(key, |event| event.post_to_pid(pid as i32));
    }

    pub fn system_key(key: super::Key) {
        post_key(key, |event| event.post(CGEventTapLocation::HID));
    }

    fn post_key(key: super::Key, post: impl Fn(CGEvent)) {
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(
                source(),
                match key {
                    super::Escape => 53,
                    super::V => 9,
                    super::I => 34,
                    super::Backspace => 51,
                    super::L => 37,
                    super::A => 0,
                    super::U => 32,
                    super::S => 1,
                    super::Right => 124,
                    super::Tab => 48,
                    super::Enter => 36,
                    super::Down => 125,
                },
                down,
            )
            .unwrap();
            event.set_flags(CGEventFlags::empty());
            post(event);
        }
    }

    pub fn check_size(window: &gpui_kit::Window, height: i32) {
        let w = witness(window);
        let content = w.contentView().unwrap();
        // A drawable arriving a frame before its resize must stay at 1:1 scale.
        assert_eq!(
            render_view(window).layerContentsPlacement(),
            objc2_app_kit::NSViewLayerContentsPlacement::TopLeft
        );
        let size = content.bounds().size;
        assert_eq!((size.width, size.height), (600., height as f64));
        assert_eq!(window.viewport_size().height, gpui_kit::px(height as f32));
    }

    pub fn check_glass(window: &gpui_kit::Window, dark: bool) {
        if !objc2::available!(macos = 26.0) {
            return;
        }
        let host = witness(window).contentView().unwrap();
        let glass = host
            .subviews()
            .iter()
            .filter_map(|view| view.downcast::<NSGlassEffectView>().ok())
            .collect::<Vec<_>>();
        let [glass] = glass.as_slice() else {
            panic!("Expected one native glass view behind the launcher");
        };
        // SAFETY: Both are immutable AppKit appearance names.
        let expected = unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        assert_eq!(&*glass.effectiveAppearance().name(), expected);
        assert_eq!(glass.cornerRadius(), 26.);
        assert_eq!(
            glass.isHidden(),
            NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
        );
        if !glass.isHidden() {
            let bounds = host.bounds();
            let frame = glass.frame();
            assert_eq!(frame.origin.x, bounds.origin.x);
            assert_eq!(frame.size.width, bounds.size.width);
            assert!((zackig_core::FIELD_HEIGHT..=bounds.size.height).contains(&frame.size.height));
            if host.isFlipped() {
                assert_eq!(frame.origin.y, bounds.origin.y);
            } else {
                assert_eq!(
                    frame.origin.y + frame.size.height,
                    bounds.origin.y + bounds.size.height
                );
            }
        }
    }

    pub fn raise(window: &gpui_kit::Window) {
        let w = witness(window);
        w.setLevel(3);
        w.orderFrontRegardless();
    }

    pub fn is_main(window: &gpui_kit::Window) -> bool {
        witness(window).isMainWindow()
    }

    fn witness(window: &gpui_kit::Window) -> objc2::rc::Retained<NSWindow> {
        render_view(window).window().unwrap()
    }

    fn render_view(window: &gpui_kit::Window) -> &NSView {
        let RawWindowHandle::AppKit(raw) = HasWindowHandle::window_handle(window).unwrap().as_raw()
        else {
            unreachable!()
        };
        // SAFETY: GPUI owns the view during this main-thread callback.
        unsafe { raw.ns_view.cast::<NSView>().as_ref() }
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
pub mod native {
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

    pub fn front_pid() -> u32 {
        let mut pid = 0;
        // SAFETY: the OS writes only to the local PID.
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        }
        pid
    }
    pub fn resources() {
        use windows_sys::Win32::{
            Foundation::FILETIME,
            System::{ProcessStatus::*, Threading::*},
        };
        // SAFETY: query this process with buffers matching the supplied sizes.
        unsafe {
            let process = GetCurrentProcess();
            let mut usage = PROCESS_MEMORY_COUNTERS_EX::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            assert_ne!(
                GetProcessMemoryInfo(process, (&raw mut usage).cast(), size),
                0
            );
            let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
            assert_ne!(
                GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user),
                0
            );
            let ticks = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) | v.dwLowDateTime as u64;
            println!(
                "{} {} {}",
                (ticks(kernel) + ticks(user)) as f64 / 1e7,
                usage.PrivateUsage,
                usage.WorkingSetSize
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
    const CHORD: [VIRTUAL_KEY; 4] = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_J];

    pub fn chord_released() -> bool {
        // On the foreground GUI thread, GetKeyState reflects the state used
        // by TranslateMessage. GetAsyncKeyState alone can report release
        // before that thread has consumed the modifier-up messages.
        // SAFETY: query only the keyboard state and the caller's message queue.
        unsafe {
            CHORD
                .into_iter()
                .all(|vk| GetAsyncKeyState(i32::from(vk)) >= 0 && GetKeyState(i32::from(vk)) >= 0)
                && GetQueueStatus(QS_KEY) >> 16 == 0
        }
    }

    pub fn toggle(pid: u32) {
        foreground(pid);
        let keys = CHORD;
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
            super::Backspace => VK_BACK,
            super::L => VK_L,
            super::A => VK_A,
            super::U => VK_U,
            super::S => VK_S,
            super::Right => VK_RIGHT,
            super::Tab => VK_TAB,
            super::Enter => VK_RETURN,
            super::Down => VK_DOWN,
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
