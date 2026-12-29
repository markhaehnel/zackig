use crate::ClipboardError;
use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND},
    Globalization::GetUserDefaultLocaleName,
    System::{DataExchange::*, Memory::*},
};

const CF_UNICODETEXT: u32 = 13;

pub fn system_locale() -> String {
    let mut name = [0; 85];
    // SAFETY: provide room for LOCALE_NAME_MAX_LENGTH UTF-16 units.
    let count = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..(count as usize).saturating_sub(1)])
}

pub(super) fn copy(window: HWND, text: &str) -> Result<(), ClipboardError> {
    let data: Vec<_> = text.encode_utf16().chain([0]).collect();
    // SAFETY: fill the movable buffer before opening the clipboard. The
    // system takes ownership only on SetClipboardData success.
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(data.as_slice()));
        if handle.is_null() {
            return Err(ClipboardError);
        }
        let dest = GlobalLock(handle).cast::<u16>();
        if dest.is_null() {
            GlobalFree(handle);
            return Err(ClipboardError);
        }
        dest.copy_from_nonoverlapping(data.as_ptr(), data.len());
        GlobalUnlock(handle);
        if OpenClipboard(window) == 0 {
            GlobalFree(handle);
            return Err(ClipboardError);
        }
        let sent = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, handle).is_null();
        let closed = CloseClipboard() != 0;
        if !sent {
            GlobalFree(handle);
        }
        (sent && closed).then_some(()).ok_or(ClipboardError)
    }
}

#[test]
#[ignore = "requires permission to create a disposable window station"]
fn copy_modes_native() {
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::{
            Foundation::GENERIC_ALL, System::StationsAndDesktops::*, UI::WindowsAndMessaging::*,
        },
        core::w,
    };
    // A window station belongs to the process. Run in a dedicated test
    // process so neither a panic nor another test can share the station.
    const CHILD: &str = "ZACKIG_PRIVATE_STATION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "windows::clipboard::copy_modes_native",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    // SAFETY: all handles are private to the child and released on exit.
    // Fail closed before any clipboard operation unless the new station
    // and its desktop are active for this thread.
    unsafe {
        let name: Vec<_> = format!("ZackigCopy{}\0", std::process::id())
            .encode_utf16()
            .collect();
        const CWF_CREATE_ONLY: u32 = 1;
        let station = CreateWindowStationW(
            name.as_ptr(),
            CWF_CREATE_ONLY,
            WINSTA_ALL_ACCESS as u32,
            null(),
        );
        assert!(!station.is_null());
        assert_ne!(station, GetProcessWindowStation());
        assert_ne!(SetProcessWindowStation(station), 0);
        let desktop = CreateDesktopW(w!("CopyTest"), null(), null(), 0, GENERIC_ALL, null());
        assert!(!desktop.is_null());
        assert_ne!(SetThreadDesktop(desktop), 0);
        assert_eq!(GetProcessWindowStation(), station);
        let owner = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!owner.is_null());
        for text in ["304,8", "304,8 mm", "75,000 cm²"] {
            copy(owner, text).unwrap();
            assert_ne!(OpenClipboard(owner), 0);
            let block = GetClipboardData(CF_UNICODETEXT);
            assert!(!block.is_null());
            let expected: Vec<_> = text.encode_utf16().chain([0]).collect();
            assert!(GlobalSize(block) >= expected.len() * 2);
            let ptr = GlobalLock(block).cast::<u16>();
            assert!(!ptr.is_null());
            assert_eq!(std::slice::from_raw_parts(ptr, expected.len()), expected);
            GlobalUnlock(block);
            assert_ne!(CloseClipboard(), 0);
        }
        DestroyWindow(owner);
    }
}
