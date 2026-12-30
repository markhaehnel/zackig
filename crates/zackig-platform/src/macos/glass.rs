use objc2::{MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSGlassEffectView, NSView, NSWindow, NSWindowOrderingMode, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use zackig_core::Appearance;

pub(super) struct Glass {
    view: Retained<NSGlassEffectView>,
    host: Retained<NSView>,
}

impl Glass {
    pub(super) fn install(window: &NSWindow, corner_radius: f64) -> Option<Self> {
        if !objc2::available!(macos = 26.0) {
            return None;
        }
        let host = window.contentView()?;
        let glass =
            NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(host.mtm()), host.bounds());
        glass.setCornerRadius(corner_radius);
        // GPUI stays above the material in its existing view and keeps its first responder.
        glass.setHidden(true);
        host.addSubview_positioned_relativeTo(&glass, NSWindowOrderingMode::Below, None);
        Some(Self { view: glass, host })
    }

    pub(super) fn set_appearance(&self, appearance: Appearance) {
        let name = match appearance {
            Appearance::System => None,
            // SAFETY: AppKit provides these immutable names on every supported version.
            Appearance::Light => Some(unsafe { NSAppearanceNameAqua }),
            Appearance::Dark => Some(unsafe { NSAppearanceNameDarkAqua }),
        };
        self.view
            .setAppearance(name.and_then(NSAppearance::appearanceNamed).as_deref());
    }

    pub(super) fn layout(&self, height: f64) -> bool {
        let shown = !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency();
        if self.view.isHidden() == shown {
            self.view.setHidden(!shown);
        }
        if shown {
            let bounds = self.host.bounds();
            let height = height.min(bounds.size.height);
            let y = if self.host.isFlipped() {
                bounds.origin.y
            } else {
                bounds.origin.y + bounds.size.height - height
            };
            let frame = NSRect::new(
                NSPoint::new(bounds.origin.x, y),
                NSSize::new(bounds.size.width, height),
            );
            if self.view.frame() != frame {
                self.view.setFrame(frame);
            }
        }
        shown
    }
}
