use super::window::{NativeDesktop, owner};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
use zackig_core::{Display, Rect, WorkArea};

fn area(monitor: HMONITOR) -> Option<WorkArea> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut x, mut y) = (0, 0);
    // SAFETY: local output storage. A detached monitor fails either query.
    unsafe {
        if GetMonitorInfoW(monitor, &mut info) == 0
            || GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) < 0
            || x == 0
        {
            return None;
        }
    }
    let r = info.rcWork;
    Some(WorkArea::from_physical(
        r.left.into(),
        r.top.into(),
        (r.right - r.left).into(),
        (r.bottom - r.top).into(),
        x as f64 / 96.,
    ))
}

pub(super) fn resolve(mode: Display, prior: impl FnOnce() -> Option<(HWND, u32)>) -> WorkArea {
    // SAFETY: screen coordinates and borrowed handles, validated before use.
    unsafe {
        let primary = area(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY))
            .unwrap_or_else(|| WorkArea::from_physical(0., 0., 600., 72., 1.));
        mode.resolve(primary, || match mode {
            Display::Focused => {
                let (window, pid) = prior()?;
                if owner(window) != pid {
                    return None;
                }
                area(MonitorFromWindow(window, MONITOR_DEFAULTTONULL))
            }
            Display::Cursor => {
                let mut p = POINT::default();
                if GetCursorPos(&mut p) == 0 {
                    return None;
                }
                area(MonitorFromPoint(p, MONITOR_DEFAULTTONULL))
            }
            Display::Primary => None,
        })
    }
}

impl NativeDesktop {
    pub fn place(&self, rect: Rect, scale: f64) -> bool {
        let physical = |value: f64| (value * scale).round() as i32;
        let (x, y, w, h) = (
            physical(rect.left),
            physical(rect.top),
            physical(rect.width),
            physical(rect.height),
        );
        // GPUI defers placement for hidden windows. Apply it before first reveal
        // and correct for any frame insets or WM_DPICHANGED suggested bounds.
        // SAFETY: retained GPUI popup on its owning thread, valid output buffers.
        unsafe {
            let style = GetWindowLongW(self.window, GWL_STYLE) as u32;
            if style & WS_POPUP == 0 {
                SetWindowLongW(
                    self.window,
                    GWL_STYLE,
                    ((style & !WS_OVERLAPPEDWINDOW) | WS_POPUP) as i32,
                );
            }
            let position = |left, top, width, height| {
                SetWindowPos(
                    self.window,
                    std::ptr::null_mut(),
                    left,
                    top,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
                ) != 0
            };
            if !position(x, y, w, h) {
                return false;
            }
            let mut client = RECT::default();
            let mut frame = RECT::default();
            let mut origin = POINT::default();
            if GetClientRect(self.window, &mut client) == 0
                || GetWindowRect(self.window, &mut frame) == 0
                || ClientToScreen(self.window, &mut origin) == 0
            {
                return false;
            }
            (origin.x == x && origin.y == y && client.right == w && client.bottom == h)
                || position(
                    x + frame.left - origin.x,
                    y + frame.top - origin.y,
                    w + frame.right - frame.left - client.right,
                    h + frame.bottom - frame.top - client.bottom,
                )
        }
    }
}
