use crate::ClipboardError;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{NSLocale, NSString};

pub fn system_locale() -> String {
    let name = NSLocale::currentLocale().localeIdentifier().to_string();
    name.split('@').next().unwrap_or_default().replace('_', "-")
}

pub(super) fn copy(text: &str) -> Result<(), ClipboardError> {
    // AppKit may return nil if the pasteboard server is unavailable.
    // SAFETY: +generalPasteboard returns an autoreleased NSPasteboard.
    let board: Option<objc2::rc::Retained<NSPasteboard>> =
        unsafe { objc2::msg_send![objc2::class!(NSPasteboard), generalPasteboard] };
    write(board.as_deref().ok_or(ClipboardError)?, text)
}

fn write(board: &NSPasteboard, text: &str) -> Result<(), ClipboardError> {
    let string = NSString::from_str(text);
    board.clearContents();
    // SAFETY: immutable pasteboard type constant provided by AppKit.
    board
        .setString_forType(&string, unsafe { NSPasteboardTypeString })
        .then_some(())
        .ok_or(ClipboardError)
}

#[test]
#[ignore = "requires a desktop session with a pasteboard server"]
fn copy_modes_native() {
    objc2::rc::autoreleasepool(|_| {
        let board = NSPasteboard::pasteboardWithUniqueName();
        for text in ["304,8", "304,8 mm", "75,000 cm²"] {
            write(&board, text).unwrap();
            assert_eq!(
                board
                    .stringForType(unsafe { NSPasteboardTypeString })
                    .unwrap()
                    .to_string(),
                text
            );
        }
        // SAFETY: only dispose of the unique named board we own.
        unsafe {
            let _: () = objc2::msg_send![&*board, releaseGlobally];
        }
    });
}
