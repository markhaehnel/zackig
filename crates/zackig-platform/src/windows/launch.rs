use super::catalog;
use crate::{DispatchStage, Registrations, Target};
use std::{
    collections::VecDeque,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Command,
    ptr,
    sync::Mutex,
};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance},
        UI::Shell::*,
    },
    core::{HSTRING, PCWSTR},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    System::Threading::*,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::*,
    },
};
use zackig_core::{ActionError, AppAction, AppId};

pub(crate) fn dispatch(
    id: &AppId,
    target: Target,
    action: AppAction,
    _: bool,
    current: impl Fn(DispatchStage) -> bool,
) -> Result<(), ActionError> {
    let _com = catalog::Apartment::enter().map_err(|_| ActionError::Failed)?;
    match target {
        Target::Package(name) => {
            if action == AppAction::Reveal {
                return Err(ActionError::Unavailable);
            }
            let mut apps = Registrations::default();
            catalog::packages(&mut apps).map_err(|_| ActionError::Failed)?;
            if !apps.entries.contains_key(id) || !current(DispatchStage::Submit) {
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
                if !current(DispatchStage::Submit) {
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
            if catalog::executable(&path).as_ref() != Some(&path) || !current(DispatchStage::Submit)
            {
                return Err(ActionError::Unavailable);
            }
            if action == AppAction::Reveal {
                return reveal(&path);
            }
            let window = (action == AppAction::Open)
                .then(|| recent_window(&path))
                .flatten();
            if !current(DispatchStage::Submit) {
                return Err(ActionError::Unavailable);
            }
            if let Some(identity) = window {
                let window = identity.hwnd as HWND;
                // SAFETY: recheck the selected top-level window's owner. Don't
                // start a duplicate if Windows refuses foreground permission.
                unsafe {
                    if WindowIdentity::capture(window) != Some(identity)
                        || !current(DispatchStage::Submit)
                    {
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

// HWND and PID can both be recycled. Keep only a bounded, process-local
// foreground history with owner thread and process creation time, no titles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WindowIdentity {
    hwnd: usize,
    pid: u32,
    thread: u32,
    started: u64,
}

impl WindowIdentity {
    fn capture(window: HWND) -> Option<Self> {
        // SAFETY: all output structures are local. Only query access is needed.
        unsafe {
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(window, &mut pid);
            if thread == 0 || pid == 0 {
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut created = FILETIME::default();
            let mut exit = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            let ok = GetProcessTimes(process, &mut created, &mut exit, &mut kernel, &mut user);
            CloseHandle(process);
            (ok != 0).then_some(Self {
                hwnd: window as usize,
                pid,
                thread,
                started: u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime),
            })
        }
    }

    fn matches(self, path: &Path) -> bool {
        let window = self.hwnd as HWND;
        suitable(window)
            && Self::capture(window) == Some(self)
            && image(self.pid).is_some_and(|p| catalog::shell_path(&p) == path)
    }
}

#[derive(Clone, Default)]
struct RecentWindows(VecDeque<WindowIdentity>);

impl RecentWindows {
    fn remember(&mut self, identity: WindowIdentity) {
        self.0.retain(|entry| entry.hwnd != identity.hwnd);
        self.0.push_front(identity);
        self.0.truncate(128);
    }

    fn newest(&self, suitable: impl Fn(&WindowIdentity) -> bool) -> Option<WindowIdentity> {
        self.0.iter().copied().find(suitable)
    }
}

static RECENT: Mutex<RecentWindows> = Mutex::new(RecentWindows(VecDeque::new()));

fn record(window: HWND) {
    if let Some(identity) = WindowIdentity::capture(window)
        && identity.pid != std::process::id()
        && let Ok(mut history) = RECENT.lock()
    {
        history.remember(identity);
    }
}

/// Keep this on the installing window's message-loop thread until shutdown.
pub struct ForegroundTracker(HWINEVENTHOOK);

impl ForegroundTracker {
    pub fn install() -> Self {
        unsafe extern "system" fn observe(
            _: HWINEVENTHOOK,
            _: u32,
            window: HWND,
            _: i32,
            _: i32,
            _: u32,
            _: u32,
        ) {
            record(window);
        }
        // SAFETY: out-of-context callbacks run on this message loop. A denied
        // hook leaves an empty history, with enumeration as the fallback.
        Self(unsafe {
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                ptr::null_mut(),
                Some(observe),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if !hook.is_null() {
                record(GetForegroundWindow());
            }
            hook
        })
    }
}

impl Drop for ForegroundTracker {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                UnhookWinEvent(self.0);
            }
        }
    }
}

fn suitable(window: HWND) -> bool {
    // SAFETY: these queries tolerate invalid handles. Keep minimized windows.
    unsafe {
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            4,
        );
        cloaked == 0
            && IsWindowVisible(window) != 0
            && GetWindow(window, GW_OWNER).is_null()
            && GetWindowLongW(window, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
                == 0
    }
}

fn recent_window(path: &Path) -> Option<WindowIdentity> {
    let path = catalog::shell_path(path);
    let history = RECENT
        .lock()
        .ok()
        .map(|recent| recent.clone())
        .unwrap_or_default();
    if let Some(window) = history.newest(|identity| identity.matches(path)) {
        return Some(window);
    }

    struct Search<'a> {
        path: &'a Path,
        found: Option<WindowIdentity>,
    }
    // SAFETY: EnumWindows runs synchronously. Use desktop stacking order when
    // the app has not had a suitable foreground window since Zackig started.
    unsafe extern "system" fn inspect(window: HWND, data: LPARAM) -> i32 {
        let search = unsafe { &mut *(data as *mut Search<'_>) };
        if let Some(identity) = WindowIdentity::capture(window)
            && identity.matches(search.path)
        {
            search.found = Some(identity);
            return 0;
        }
        1
    }
    let mut search = Search { path, found: None };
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
                dispatch(&id, Target::Package(name.clone()), op, false, |_| panic!(
                    "stale package passed validation"
                )),
                Err(ActionError::Unavailable)
            );
        }
    }

    #[test]
    fn foreground_history_prefers_minimized_and_rejects_recycled_handles() {
        let minimized = WindowIdentity {
            hwnd: 1,
            pid: 3,
            thread: 7,
            started: 100,
        };
        let other = WindowIdentity {
            hwnd: 2,
            ..minimized
        };
        let mut history = RecentWindows::default();
        history.remember(other);
        history.remember(minimized);
        let visible_then_minimized = [other, minimized];
        assert_eq!(
            history.newest(|id| visible_then_minimized.contains(id)),
            Some(minimized)
        );
        for recycled in [
            WindowIdentity {
                started: 101,
                ..minimized
            },
            WindowIdentity {
                thread: 8,
                ..minimized
            },
        ] {
            assert_eq!(
                history.newest(|id| [recycled, other].contains(id)),
                Some(other)
            );
        }
        assert_eq!(history.newest(|_| false), None);
    }
}
