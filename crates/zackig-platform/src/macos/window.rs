use super::glass::Glass;
use crate::{Desktop, Targets};
use objc2::rc::Retained;
use objc2_app_kit::{NSRunningApplication, NSView, NSWindow, NSWorkspace};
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
    targets: Targets<Retained<NSRunningApplication>>,
    glass: Option<Glass>,
}

impl NativeDesktop {
    pub fn install_glass(&mut self, corner_radius: f64) {
        self.glass = Glass::install(&self.window, corner_radius);
    }

    pub fn set_glass_appearance(&self, appearance: zackig_core::Appearance) {
        if let Some(glass) = &self.glass {
            glass.set_appearance(appearance);
        }
    }

    pub fn layout_glass(&self, height: f64) -> bool {
        self.glass
            .as_ref()
            .is_some_and(|glass| glass.layout(height))
    }

    pub fn reduce_motion(&self) -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    pub fn new(window: &impl HasWindowHandle) -> Option<Self> {
        objc2::MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(raw) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the borrowed AppKit handle identifies a live NSView. Retain
        // its owning window on the main thread before releasing the borrow.
        let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
        let window = view.window()?;
        // Never stretch the Metal drawable when it and the window change
        // size in adjacent compositor frames.
        view.setLayerContentsPlacement(objc2_app_kit::NSViewLayerContentsPlacement::TopLeft);
        Some(Self {
            window,
            targets: Targets::new(),
            discovery: Default::default(),
            glass: None,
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
        // The nonactivating NSPanel can become key while the previous app
        // remains active. Ordering alone would leave typing at the other app.
        self.window.makeKeyAndOrderFront(None);
        self.visible().then_some(()).ok_or(Failure::Show(id))
    }

    fn hide(&self) -> Result<(), Failure> {
        self.window.orderOut(None);
        (!self.visible()).then_some(()).ok_or(Failure::Hide)
    }

    fn restore(&self, target: TargetId) -> Result<(), Failure> {
        // AppKit releases the panel's keyboard focus when it orders out.
        // The saved app was used for display selection, not activation.
        self.targets.take(target);
        Ok(())
    }

    fn key(&self) -> bool {
        self.window.isKeyWindow()
    }
    fn visible(&self) -> bool {
        self.window.isVisible()
    }
}
