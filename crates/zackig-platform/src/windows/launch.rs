use super::{catalog, window::owner};
use crate::{Registrations, Target};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Command,
    ptr,
};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance},
        UI::Shell::*,
    },
    core::{HSTRING, PCWSTR},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    System::Threading::*,
    UI::WindowsAndMessaging::*,
};
use zackig_core::{ActionError, AppAction, AppId};

pub(crate) fn dispatch(
    id: &AppId,
    target: Target,
    action: AppAction,
    _: bool,
    current: impl Fn() -> bool,
) -> Result<(), ActionError> {
    let _com = catalog::Apartment::enter().map_err(|_| ActionError::Failed)?;
    match target {
        Target::Package(name) => {
            if action == AppAction::Reveal {
                return Err(ActionError::Unavailable);
            }
            let mut apps = Registrations::default();
            catalog::packages(&mut apps).map_err(|_| ActionError::Failed)?;
            if !apps.entries.contains_key(id) || !current() {
                return Err(ActionError::Unavailable);
            }
            // SAFETY: activate only the registered AppUserModelID. The app
            // controls whether a fresh activation can create another instance.
            unsafe {
                let manager: IApplicationActivationManager = CoCreateInstance(
                    &ApplicationActivationManager,
                    None,
                    CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
                )
                .map_err(|_| ActionError::Failed)?;
                if !current() {
                    return Err(ActionError::Unavailable);
                }
                manager
                    .ActivateApplication(&HSTRING::from(name), PCWSTR::null(), AO_NONE)
                    .ok()
                    .filter(|pid| *pid != 0)
                    .map(|_| ())
                    .ok_or(ActionError::Failed)
            }
        }
        Target::File(path) => {
            if catalog::executable(&path).as_ref() != Some(&path) || !current() {
                return Err(ActionError::Unavailable);
            }
            if action == AppAction::Reveal {
                return reveal(&path);
            }
            let window = (action == AppAction::Open)
                .then(|| recent_window(&path))
                .flatten();
            if !current() {
                return Err(ActionError::Unavailable);
            }
            if let Some((window, pid)) = window {
                // SAFETY: recheck the selected top-level window's owner. Don't
                // start a duplicate if Windows refuses foreground permission.
                unsafe {
                    if owner(window) != pid {
                        return Err(ActionError::Unavailable);
                    }
                    if IsIconic(window) != 0 {
                        ShowWindowAsync(window, SW_RESTORE);
                    }
                    return (SetForegroundWindow(window) != 0 || GetForegroundWindow() == window)
                        .then_some(())
                        .ok_or(ActionError::Failed);
                }
            }
            // No shell parsing or shortcut arguments. CreateProcess success
            // confirms a new process, even for an app that forwards to a peer.
            Command::new(&path)
                .current_dir(path.parent().ok_or(ActionError::Unavailable)?)
                .spawn()
                .map(|_| ())
                .map_err(|_| ActionError::Failed)
        }
    }
}

fn reveal(path: &Path) -> Result<(), ActionError> {
    let name = HSTRING::from(catalog::shell_path(path).as_os_str());
    // SAFETY: a single absolute PIDL selects that file in its parent folder.
    unsafe {
        let mut item = ptr::null_mut();
        SHParseDisplayName(&name, None, &mut item, 0, None).map_err(|_| ActionError::Failed)?;
        let result = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        result.map_err(|_| ActionError::Failed)
    }
}

fn image(pid: u32) -> Option<PathBuf> {
    let mut buffer = vec![0; 32768];
    let mut len = buffer.len() as u32;
    // SAFETY: query only the image name with a bounded writable buffer.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let ok =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| OsString::from_wide(&buffer[..len as usize]).into())
    }
}

fn recent_window(path: &Path) -> Option<(HWND, u32)> {
    struct Search<'a> {
        path: &'a Path,
        found: Option<(HWND, u32)>,
    }
    // SAFETY: EnumWindows runs synchronously in desktop stacking order.
    // Ignore hidden, cloaked, helper and owned windows, keeping minimized ones.
    unsafe extern "system" fn inspect(window: HWND, data: LPARAM) -> i32 {
        unsafe {
            let search = &mut *(data as *mut Search<'_>);
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                4,
            );
            if cloaked != 0
                || IsWindowVisible(window) == 0
                || !GetWindow(window, GW_OWNER).is_null()
                || GetWindowLongW(window, GWL_EXSTYLE) as u32
                    & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
                    != 0
            {
                return 1;
            }
            let pid = owner(window);
            if image(pid).is_some_and(|p| catalog::shell_path(&p) == search.path) {
                search.found = Some((window, pid));
                return 0;
            }
            1
        }
    }
    let mut search = Search {
        path: catalog::shell_path(path),
        found: None,
    };
    unsafe {
        EnumWindows(Some(inspect), (&mut search as *mut Search<'_>) as LPARAM);
    }
    search.found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "read AppsFolder to reject a stale synthetic package registration"]
    fn unregistered_package() {
        let name = "ZackigMissing_123!App".to_string();
        let id = AppId(format!("package:{name}"));
        for op in [AppAction::Reveal, AppAction::Open] {
            assert_eq!(
                dispatch(&id, Target::Package(name.clone()), op, false, || panic!(
                    "stale package passed validation"
                )),
                Err(ActionError::Unavailable)
            );
        }
    }
}
