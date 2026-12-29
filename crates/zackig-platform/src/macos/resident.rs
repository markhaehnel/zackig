use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub fn open_config(path: &Path) -> io::Result<()> {
    Command::new("/usr/bin/open")
        .arg("-e")
        .arg(path)
        .status()?
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other("Cannot open config"))
}

const LABEL: &str = "local.zackig.launcher";

fn agent() -> io::Result<(PathBuf, plist::Value)> {
    let path = dirs::home_dir()
        .ok_or_else(|| io::Error::other("Missing home directory"))?
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"));
    let exe = std::env::current_exe()?
        .into_os_string()
        .into_string()
        .map_err(|_| io::ErrorKind::InvalidData)?;
    let mut dict = plist::Dictionary::new();
    dict.insert("Label".into(), LABEL.into());
    dict.insert(
        "ProgramArguments".into(),
        plist::Value::Array(vec![exe.into()]),
    );
    dict.insert("RunAtLoad".into(), true.into());
    Ok((path, plist::Value::Dictionary(dict)))
}

pub fn owns_login() -> bool {
    agent().is_ok_and(|(path, value)| plist::Value::from_file(path).is_ok_and(|v| v == value))
}

pub fn set_login(enable: bool) -> io::Result<()> {
    let (path, value) = agent()?;
    if path.try_exists()? {
        if plist::Value::from_file(&path).map_err(io::Error::other)? != value {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        if !enable {
            fs::remove_file(path)?;
        }
    } else if enable {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        value.to_writer_xml(&mut tmp).map_err(io::Error::other)?;
        tmp.persist_noclobber(path)?;
    }
    Ok(())
}

// global-hotkey 0.11 removes its macOS callback before checking the OS
// result. Keep exclusive Carbon handles until unregistration succeeds.
use keyboard_types::{Code, Modifiers};
use std::{cell::RefCell, collections::HashMap, ffi::c_void, ptr};
use zackig_core::Shortcut;

type Handle = *mut c_void;
#[repr(C, packed(2))]
#[derive(Clone, Copy)]
struct Pair(u32, u32);

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Handle;
    fn GetEventKind(event: Handle) -> u32;
    fn GetEventParameter(
        event: Handle,
        name: u32,
        kind: u32,
        actual: *mut u32,
        len: usize,
        used: *mut usize,
        data: Handle,
    ) -> i32;
    fn InstallEventHandler(
        target: Handle,
        handler: unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
        count: usize,
        kinds: *const Pair,
        data: Handle,
        result: *mut Handle,
    ) -> i32;
    fn RemoveEventHandler(handler: Handle) -> i32;
    fn RegisterEventHotKey(
        key: u32,
        mods: u32,
        id: Pair,
        target: Handle,
        options: u32,
        result: *mut Handle,
    ) -> i32;
    fn UnregisterEventHotKey(key: Handle) -> i32;
}
const SIGNATURE: u32 = u32::from_be_bytes(*b"Zckg");
const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const NOT_HANDLED: i32 = -9874;
const PRESS: u32 = 5;
const RELEASE: u32 = 6;
type Callback = Box<dyn Fn(u32, bool)>;
thread_local! {
    static CALLBACK:RefCell<Option<Callback>>=const{RefCell::new(None)};
}

unsafe extern "C" fn shortcut_event(_: Handle, event: Handle, _: Handle) -> i32 {
    let mut id = Pair(0, 0);
    // SAFETY: Carbon passes a live keyboard event and writes at most one hotkey ID.
    let result = unsafe {
        GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            ptr::null_mut(),
            size_of::<Pair>(),
            ptr::null_mut(),
            ptr::from_mut(&mut id).cast(),
        )
    };
    if result != 0 || id.0 != SIGNATURE {
        return NOT_HANDLED;
    }
    // SAFETY: event remains live throughout this handler.
    let down = unsafe { GetEventKind(event) } == PRESS;
    CALLBACK.with(|slot| {
        if let Some(send) = slot.borrow().as_ref() {
            send(id.1, down);
        }
    });
    0
}

pub struct ShortcutManager {
    handler: Handle,
    keys: RefCell<HashMap<u32, Handle>>,
}
impl ShortcutManager {
    pub fn new(send: impl Fn(u32, bool) + 'static) -> Option<Self> {
        objc2::MainThreadMarker::new()?;
        if CALLBACK.with(|s| s.borrow().is_some()) {
            return None;
        }
        let mut handler = ptr::null_mut();
        let kinds = [Pair(KEYBOARD, PRESS), Pair(KEYBOARD, RELEASE)];
        // SAFETY: install once on the main event target. Carbon copies the
        // event types. No raw Rust callback context survives this call.
        if unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                shortcut_event,
                kinds.len(),
                kinds.as_ptr(),
                ptr::null_mut(),
                &mut handler,
            )
        } != 0
        {
            return None;
        }
        CALLBACK.with(|s| s.replace(Some(Box::new(send))));
        Some(Self {
            handler,
            keys: RefCell::default(),
        })
    }
    pub fn contains(&self, id: u32) -> bool {
        self.keys.borrow().contains_key(&id)
    }
    pub fn register(&self, key: Shortcut, id: u32) -> bool {
        let Some(code) = scan_code(key.key) else {
            return false;
        };
        if self.contains(id) {
            return false;
        }
        let mut mods = 0;
        for (flag, mask) in [
            (Modifiers::META, 256),
            (Modifiers::SHIFT, 512),
            (Modifiers::ALT, 2048),
            (Modifiers::CONTROL, 4096),
        ] {
            if key.modifiers.contains(flag) {
                mods |= mask;
            }
        }
        let mut handle = ptr::null_mut();
        // SAFETY: the manager is main-thread only. Request an exclusive
        // registration with a live output slot and retain the returned handle.
        if unsafe {
            RegisterEventHotKey(
                code,
                mods,
                Pair(SIGNATURE, id),
                GetApplicationEventTarget(),
                1,
                &mut handle,
            )
        } != 0
        {
            return false;
        }
        self.keys.borrow_mut().insert(id, handle);
        true
    }
    pub fn unregister(&self, id: u32) -> bool {
        let Some(&key) = self.keys.borrow().get(&id) else {
            return false;
        };
        // SAFETY: key remains owned until the OS confirms removal.
        if unsafe { UnregisterEventHotKey(key) } != 0 {
            return false;
        }
        self.keys.borrow_mut().remove(&id);
        true
    }
}
impl Drop for ShortcutManager {
    fn drop(&mut self) {
        CALLBACK.with(|s| s.take());
        // SAFETY: release remaining registrations before removing the handler.
        unsafe {
            for key in self.keys.get_mut().values() {
                UnregisterEventHotKey(*key);
            }
            RemoveEventHandler(self.handler);
        }
    }
}

fn scan_code(code: Code) -> Option<u32> {
    use Code::*;
    // ANSI virtual keys for the vocabulary accepted by Config.
    Some(match code {
        Space => 49,
        KeyA => 0,
        KeyB => 11,
        KeyC => 8,
        KeyD => 2,
        KeyE => 14,
        KeyF => 3,
        KeyG => 5,
        KeyH => 4,
        KeyI => 34,
        KeyJ => 38,
        KeyK => 40,
        KeyL => 37,
        KeyM => 46,
        KeyN => 45,
        KeyO => 31,
        KeyP => 35,
        KeyQ => 12,
        KeyR => 15,
        KeyS => 1,
        KeyT => 17,
        KeyU => 32,
        KeyV => 9,
        KeyW => 13,
        KeyX => 7,
        KeyY => 16,
        KeyZ => 6,
        Digit0 => 29,
        Digit1 => 18,
        Digit2 => 19,
        Digit3 => 20,
        Digit4 => 21,
        Digit5 => 23,
        Digit6 => 22,
        Digit7 => 26,
        Digit8 => 28,
        Digit9 => 25,
        F1 => 122,
        F2 => 120,
        F3 => 99,
        F4 => 118,
        F5 => 96,
        F6 => 97,
        F7 => 98,
        F8 => 100,
        F9 => 101,
        F10 => 109,
        F11 => 103,
        F12 => 111,
        _ => return None,
    })
}
