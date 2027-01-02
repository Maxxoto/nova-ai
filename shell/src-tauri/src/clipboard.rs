//! Copying a finished answer to the pasteboard.
//!
//! This is the panel's Copy action: the answer goes to the system pasteboard
//! and nothing is written into another application.

/// Puts `text` on the system pasteboard.
#[tauri::command]
pub fn copy_answer(text: String) -> Result<(), String> {
    if text.is_empty() {
        return Err("there is no answer to copy".to_string());
    }
    platform::copy_text(&text)
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    pub fn copy_text(text: &str) -> Result<(), String> {
        let board = NSPasteboard::generalPasteboard();
        let kind = unsafe { NSPasteboardTypeString };
        // clearContents claims the pasteboard, so keep the string that was
        // there in case the write is refused and restore it instead of
        // destroying it. Only string contents are preserved: an image, file
        // URL or rich item cannot be restored by this path.
        let previous = board.stringForType(kind);
        board.clearContents();
        let value = NSString::from_str(text);
        if board.setString_forType(&value, kind) {
            Ok(())
        } else {
            if let Some(previous) = previous {
                board.clearContents();
                let _ = board.setString_forType(&previous, kind);
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_answer_refuses_empty_text_without_touching_the_pasteboard() {
        assert_eq!(
            copy_answer(String::new()),
            Err("there is no answer to copy".to_string())
        );
    }
}
