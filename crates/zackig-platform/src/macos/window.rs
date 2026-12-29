use crate::{Desktop, Targets};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSRunningApplication, NSView, NSWindow,
    NSWorkspace,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::io;
use zackig_core::{Activation, Failure, TargetId};

pub(crate) fn session_id() -> io::Result<u32> {
    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SessionGetInfo(session: u32, id: *mut u32, attributes: *mut u32) -> i32;
    }
    let mut id = 0;
    // SAFETY: callerSecuritySession, writable ID storage, optional attributes.
    let status = unsafe { SessionGetInfo(u32::MAX, &mut id, std::ptr::null_mut()) };
    if status == 0 {
        Ok(id)
    } else {
        Err(io::Error::other(format!(
            "SessionGetInfo failed ({status})"
        )))
    }
}

pub struct NativeDesktop {
    pub discovery: std::sync::Arc<crate::Discovery>,
    pub(super) window: Retained<NSWindow>,
    app: Retained<NSApplication>,
    targets: Targets<Retained<NSRunningApplication>>,
}

impl NativeDesktop {
    pub fn new(window: &impl HasWindowHandle) -> Option<Self> {
        let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
        let RawWindowHandle::AppKit(raw) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the borrowed AppKit handle identifies a live NSView. Retain
        // its owning window on the main thread before releasing the borrow.
        let window = unsafe { raw.ns_view.cast::<NSView>().as_ref() }.window()?;
        Some(Self {
            window,
            app,
            targets: Targets::new(),
            discovery: Default::default(),
        })
    }
}

impl Desktop for NativeDesktop {
    fn copy(&self, text: &str) -> Result<(), crate::ClipboardError> {
        super::clipboard::copy(text)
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
        let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        (front.processIdentifier() != std::process::id() as i32)
            .then(|| self.targets.capture(front))
    }

    fn show(&self, id: Activation) -> Result<(), Failure> {
        self.window.setLevel(3);
        self.app.activate();
        self.window.makeKeyAndOrderFront(None);
        self.visible().then_some(()).ok_or(Failure::Show(id))
    }

    fn hide(&self) -> Result<(), Failure> {
        self.window.orderOut(None);
        (!self.visible()).then_some(()).ok_or(Failure::Hide)
    }

    fn restore(&self, target: TargetId) -> Result<(), Failure> {
        let Some(prior) = self.targets.take(target) else {
            return Ok(());
        };
        if prior.isTerminated() || !self.app.isActive() {
            return Ok(());
        }
        self.app.yieldActivationToApplication(&prior);
        prior
            .activateWithOptions(NSApplicationActivationOptions::empty())
            .then_some(())
            .ok_or(Failure::Restore(target))
    }

    fn key(&self) -> bool {
        self.app.isActive() && self.window.isKeyWindow()
    }
    fn visible(&self) -> bool {
        self.window.isVisible()
    }
}
