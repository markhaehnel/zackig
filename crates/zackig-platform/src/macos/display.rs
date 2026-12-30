use super::window::NativeDesktop;
use core_foundation::{dictionary::CFDictionary, number::CFNumber, string::CFString};
use core_graphics::{geometry::CGRect, window::*};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSEvent, NSRunningApplication, NSScreen};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use zackig_core::{Display, Rect, WorkArea};

// Window Server returns visible windows in front-to-back order. Only inspect
// geometry for the front application's first ordinary window. No AX prompt.
fn focused(pid: i32) -> Option<CGRect> {
    let ids = create_window_list(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
        kCGNullWindowID,
    )?;
    let descriptions = create_description_from_array(ids)?;
    for item in descriptions.iter() {
        let number = |name| {
            item.find(&CFString::new(name))?
                .downcast::<CFNumber>()?
                .to_i32()
        };
        if number("kCGWindowOwnerPID") == Some(pid) && number("kCGWindowLayer") == Some(0) {
            let bounds = item
                .find(&CFString::new("kCGWindowBounds"))?
                .downcast::<CFDictionary>()?;
            return CGRect::from_dict_representation(&bounds);
        }
    }
    None
}

pub(super) fn resolve(
    mode: Display,
    prior: impl FnOnce() -> Option<Retained<NSRunningApplication>>,
) -> WorkArea {
    let screens = NSScreen::screens(MainThreadMarker::new().unwrap());
    let Some(primary) = screens.firstObject() else {
        return WorkArea::from_physical(0., 0., 600., 72., 1.);
    };
    let height = primary.frame().size.height;
    let area = |screen: &NSScreen| {
        let r = screen.visibleFrame();
        WorkArea {
            left: r.origin.x,
            top: height - r.origin.y - r.size.height,
            width: r.size.width,
            height: r.size.height,
            scale: screen.backingScaleFactor(),
        }
    };
    mode.resolve(area(&primary), || {
        let p = match mode {
            Display::Cursor => NSEvent::mouseLocation(),
            Display::Focused => {
                let app = prior()?;
                if app.isTerminated() {
                    return None;
                }
                let r = focused(app.processIdentifier())?;
                NSPoint::new(
                    r.origin.x + r.size.width / 2.,
                    height - r.origin.y - r.size.height / 2.,
                )
            }
            Display::Primary => return None,
        };
        screens
            .iter()
            .find(|s| {
                let r = s.frame();
                p.x >= r.origin.x
                    && p.x < r.origin.x + r.size.width
                    && p.y >= r.origin.y
                    && p.y < r.origin.y + r.size.height
            })
            .map(|s| area(&s))
    })
}

impl NativeDesktop {
    pub fn place(&self, rect: Rect, _scale: f64) -> bool {
        let style = self.window.styleMask();
        // Borderless is zero. Keep the nonactivating style set when GPUI
        // created the panel so AppKit can give it keyboard focus.
        let borderless = style & objc2_app_kit::NSWindowStyleMask::NonactivatingPanel;
        if style != borderless {
            let responder = self.window.firstResponder();
            self.window.setStyleMask(borderless);
            self.window
                .setAnimationBehavior(objc2_app_kit::NSWindowAnimationBehavior::None);
            self.window.makeFirstResponder(responder.as_deref());
        }
        let Some(primary) = NSScreen::screens(MainThreadMarker::new().unwrap()).firstObject()
        else {
            return false;
        };
        let y = primary.frame().size.height - rect.top - rect.height;
        self.window.setFrame_display(
            NSRect::new(
                NSPoint::new(rect.left, y),
                NSSize::new(rect.width, rect.height),
            ),
            false,
        );
        true
    }
}
