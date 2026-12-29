use crate::{Desktop, Targets};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::io;
use windows_sys::Win32::{
    Foundation::HWND, System::RemoteDesktop::ProcessIdToSessionId, UI::WindowsAndMessaging::*,
};
use zackig_core::{Activation, Failure, TargetId};

pub(crate) fn session_id() -> io::Result<u32> {
    let mut id = 0;
    // SAFETY: a live process and writable session identifier.
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}

pub(super) fn owner(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: invalid and destroyed handles return zero.
    unsafe {
        GetWindowThreadProcessId(window, &mut pid);
    }
    pid
}

pub struct NativeDesktop {
    pub discovery: std::sync::Arc<crate::Discovery>,
    pub(super) window: HWND,
    targets: Targets<(HWND, u32)>,
}

impl NativeDesktop {
    pub fn new(window: &impl HasWindowHandle) -> Option<Self> {
        let RawWindowHandle::Win32(raw) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        let window = raw.hwnd.get() as HWND;
        Some(Self {
            window,
            targets: Targets::new(),
            discovery: Default::default(),
        })
    }
}

impl Desktop for NativeDesktop {
    fn copy(&self, text: &str) -> Result<(), crate::ClipboardError> {
        super::clipboard::copy(self.window, text)
    }

    fn discovery(&self) -> &crate::Discovery {
        &self.discovery
    }
    fn work_area(
        &self,
        mode: zackig_core::Display,
        prior: Option<TargetId>,
    ) -> zackig_core::WorkArea {
        super::display::resolve(mode, || prior.and_then(|id| self.targets.lookup(id)))
    }

    fn foreground(&self) -> Option<TargetId> {
        // SAFETY: querying the current desktop on GPUI's event thread.
        let window = unsafe { GetForegroundWindow() };
        let pid = owner(window);
        (pid != 0 && pid != std::process::id()).then(|| self.targets.capture((window, pid)))
    }

    fn show(&self, id: Activation) -> Result<(), Failure> {
        // SAFETY: this is GPUI's retained window on its owner thread.
        unsafe {
            // Foreground policy can deny a manual launch. Leave a visible,
            // clickable panel, without retries or overriding the foreground lock.
            ShowWindow(self.window, SW_SHOWNA);
            if !self.key() {
                SetForegroundWindow(self.window);
            }
        }
        self.visible().then_some(()).ok_or(Failure::Show(id))
    }

    fn hide(&self) -> Result<(), Failure> {
        // SAFETY: the owning window remains alive while the panel is resident.
        unsafe {
            ShowWindow(self.window, SW_HIDE);
        }
        (!self.visible()).then_some(()).ok_or(Failure::Hide)
    }

    fn restore(&self, target: TargetId) -> Result<(), Failure> {
        let Some((prior, pid)) = self.targets.take(target) else {
            return Ok(());
        };
        // SAFETY: verify the original owner and visibility. Hiding can already
        // transfer focus. Never override another foreground window.
        unsafe {
            let current = GetForegroundWindow();
            if (!current.is_null() && current != self.window)
                || owner(prior) != pid
                || IsWindowVisible(prior) == 0
            {
                return Ok(());
            }
            (SetForegroundWindow(prior) != 0)
                .then_some(())
                .ok_or(Failure::Restore(target))
        }
    }

    fn key(&self) -> bool {
        // SAFETY: comparison only.
        unsafe { GetForegroundWindow() == self.window }
    }
    fn visible(&self) -> bool {
        // SAFETY: querying GPUI's retained window.
        unsafe { IsWindowVisible(self.window) != 0 }
    }
}
