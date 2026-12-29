use super::catalog;
use crate::{DispatchStage, Target};
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSError, NSString, NSURL};
use std::{sync::mpsc, time::Duration};
use zackig_core::{ActionError, AppAction, AppId};

pub(crate) fn dispatch(
    id: &AppId,
    target: Target,
    action: AppAction,
    precise: bool,
    current: impl Fn(DispatchStage) -> bool,
) -> Result<(), ActionError> {
    let Target::File(path) = target else {
        return Err(ActionError::Unavailable);
    };
    if !catalog::matches(&path, id) {
        return Err(ActionError::Unavailable);
    }
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let name = NSString::from_str(path.to_str().ok_or(ActionError::Unavailable)?);
        if !current(DispatchStage::Submit) {
            return Err(ActionError::Unavailable);
        }
        if action == AppAction::Reveal {
            return workspace
                .selectFile_inFileViewerRootedAtPath(Some(&name), &NSString::from_str(""))
                .then_some(())
                .ok_or(ActionError::Failed);
        }
        let url = NSURL::fileURLWithPath_isDirectory(&name, true);
        let config = NSWorkspaceOpenConfiguration::configuration();
        config.setActivates(true);
        config.setPromptsUserIfNeeded(false);
        config.setAddsToRecentItems(false);
        config.setCreatesNewApplicationInstance(action == AppAction::New);
        config.setAllowsRunningApplicationSubstitution(false);
        let (tx, rx) = mpsc::channel();
        let completion =
            RcBlock::new(move |app: *mut NSRunningApplication, error: *mut NSError| {
                // SAFETY: the completion block borrows the running app only for this call.
                let pid = unsafe { app.as_ref() }
                    .filter(|app| {
                        error.is_null()
                            && !app.isTerminated()
                            && app
                                .bundleURL()
                                .and_then(|u| u.path())
                                .is_some_and(|p| p.to_string() == path.to_string_lossy())
                    })
                    .map(|app| app.processIdentifier());
                let _ = tx.send(pid);
            });
        open_checked(
            &current,
            || {
                // Launch Services sends reopen to an already-running application.
                workspace.openApplicationAtURL_configuration_completionHandler(
                    &url,
                    &config,
                    Some(&completion),
                );
                rx.recv_timeout(Duration::from_secs(30))
                    .ok()
                    .flatten()
                    .ok_or(ActionError::Failed)
            },
            |pid| {
                if precise && action == AppAction::Open {
                    raise_window(pid, || {
                        current(DispatchStage::FollowUp)
                            && workspace
                                .frontmostApplication()
                                .is_some_and(|app| app.processIdentifier() == pid)
                    });
                }
            },
        )
    })
}

fn open_checked(
    current: impl Fn(DispatchStage) -> bool,
    submit: impl FnOnce() -> Result<i32, ActionError>,
    follow_up: impl FnOnce(i32),
) -> Result<(), ActionError> {
    if !current(DispatchStage::Submit) {
        return Err(ActionError::Unavailable);
    }
    let pid = submit()?;
    if current(DispatchStage::FollowUp) {
        follow_up(pid);
    }
    Ok(())
}

// AXIsProcessTrusted never prompts. If consent is absent, revoked, or the
// application doesn't implement AX, ordinary activation above still succeeds.
fn raise_window(pid: i32, authorized: impl Fn() -> bool) {
    use core_foundation::{
        base::{CFType, CFTypeRef, TCFType},
        boolean::CFBoolean,
        string::{CFString, CFStringRef},
    };
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
        fn AXUIElementCopyAttributeValue(
            app: CFTypeRef,
            key: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementSetAttributeValue(
            window: CFTypeRef,
            key: CFStringRef,
            value: CFTypeRef,
        ) -> i32;
        fn AXUIElementPerformAction(window: CFTypeRef, action: CFStringRef) -> i32;
    }
    // SAFETY: wrap Create/Copy results under the create rule, keep owners
    // alive while borrowing the attributes. Never ask for trust with options.
    unsafe {
        if !authorized() || !AXIsProcessTrusted() {
            return;
        }
        let raw = AXUIElementCreateApplication(pid);
        if raw.is_null() {
            return;
        }
        let app = CFType::wrap_under_create_rule(raw);
        for key in ["AXFocusedWindow", "AXMainWindow"] {
            let mut raw = std::ptr::null();
            if AXUIElementCopyAttributeValue(
                app.as_CFTypeRef(),
                CFString::new(key).as_concrete_TypeRef(),
                &mut raw,
            ) != 0
                || raw.is_null()
            {
                continue;
            }
            let window = CFType::wrap_under_create_rule(raw);
            if !authorized() {
                return;
            }
            AXUIElementSetAttributeValue(
                window.as_CFTypeRef(),
                CFString::new("AXMinimized").as_concrete_TypeRef(),
                CFBoolean::false_value().as_CFTypeRef(),
            );
            if !authorized() {
                return;
            }
            AXUIElementPerformAction(
                window.as_CFTypeRef(),
                CFString::new("AXRaise").as_concrete_TypeRef(),
            );
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn cancellation_fences_submit_and_late_ax() {
        let authorized = Cell::new(true);
        assert_eq!(
            open_checked(
                |_| false,
                || panic!("canceled before submission"),
                |_| panic!("canceled before AX")
            ),
            Err(ActionError::Unavailable)
        );
        assert_eq!(
            open_checked(
                |_| authorized.get(),
                || {
                    authorized.set(false);
                    Ok(42)
                },
                |_| panic!("superseded during callback")
            ),
            Ok(())
        );
        let raised = Cell::new(false);
        authorized.set(true);
        open_checked(
            |stage| authorized.get() || stage == DispatchStage::FollowUp,
            || {
                authorized.set(false);
                Ok(42)
            },
            |pid| raised.set(pid == 42),
        )
        .unwrap();
        assert!(
            raised.get(),
            "destination blur still permits authorized follow-up"
        );
    }
}
