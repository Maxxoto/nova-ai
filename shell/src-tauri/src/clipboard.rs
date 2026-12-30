//! Copying a finished answer to the pasteboard.
//!
//! This is the panel's Copy action: the answer goes to the system pasteboard
//! and nothing is written into another application.

/// Puts `text` on the system pasteboard.
#[tauri::command]
pub fn copy_answer(text: String) -> Result<(), String> {
    platform::copy_text(&text)
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    pub fn copy_text(text: &str) -> Result<(), String> {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        let value = NSString::from_str(text);
        let kind = unsafe { NSPasteboardTypeString };
        if board.setString_forType(&value, kind) {
            Ok(())
        } else {
            Err("the pasteboard refused the answer".to_string())
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    pub fn copy_text(_text: &str) -> Result<(), String> {
        Err("copying the answer is macOS-only".to_string())
    }
}
