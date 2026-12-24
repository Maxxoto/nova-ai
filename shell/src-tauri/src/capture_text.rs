//! On-device screen text extraction with the macOS Vision framework
//! (RFC-0021 §4.2).
//!
//! The capture store already owns the pixels; this module turns readable lines
//! on those pixels into searchable text without leaving the Mac. Extraction is
//! best-effort by design: an empty result, an unreadable image or a framework
//! error returns `None` so the capture itself is never lost.

/// Runs OCR over the encoded image bytes (PNG or JPEG) and returns trimmed
/// recognized lines joined by `\n`, or `None` when nothing was recognized or
/// extraction failed.
#[cfg(target_os = "macos")]
pub fn extract_text(image_bytes: &[u8]) -> Option<String> {
    if image_bytes.is_empty() {
        return None;
    }
    objc2::exception::catch(std::panic::AssertUnwindSafe(|| {
        extract_on_macos(image_bytes)
    }))
    .ok()
    .flatten()
}

#[cfg(target_os = "macos")]
#[link(name = "Vision", kind = "framework")]
extern "C" {}

#[cfg(target_os = "macos")]
fn extract_on_macos(image_bytes: &[u8]) -> Option<String> {
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
    use std::ptr;

    objc2::rc::autoreleasepool(|_pool| unsafe {
        let data = NSData::dataWithBytes_length(
            image_bytes.as_ptr() as *const std::ffi::c_void,
            image_bytes.len(),
        );
        let options = NSDictionary::<AnyObject, AnyObject>::new();

        let handler: Allocated<AnyObject> = msg_send![class!(VNImageRequestHandler), alloc];
        let handler: Option<Retained<AnyObject>> =
            msg_send![handler, initWithData: &*data, options: &*options];
        let handler = handler?;

        let request: Allocated<AnyObject> = msg_send![class!(VNRecognizeTextRequest), alloc];
        let request: Option<Retained<AnyObject>> = msg_send![request, init];
        let request = request?;

        // VNRequestTextRecognitionLevelAccurate = 0.
        let _: () = msg_send![&*request, setRecognitionLevel: 0isize];
        let _: () = msg_send![&*request, setUsesLanguageCorrection: true];

        let requests = NSArray::from_retained_slice(&[request.clone()]);
        let mut error: *mut AnyObject = ptr::null_mut();
        let ok: bool = msg_send![&*handler, performRequests: &*requests, error: &mut error];
        if !ok || !error.is_null() {
            return None;
        }

        let results: *mut AnyObject = msg_send![&*request, results];
        if results.is_null() {
            return None;
        }
        let count: usize = msg_send![&*results, count];
        let mut lines = Vec::new();
        for index in 0..count {
            let observation: *mut AnyObject = msg_send![&*results, objectAtIndex: index];
            if observation.is_null() {
                continue;
            }
            let candidates: *mut AnyObject = msg_send![&*observation, topCandidates: 1usize];
            if candidates.is_null() {
                continue;
            }
            let candidate: *mut AnyObject = msg_send![&*candidates, firstObject];
            if candidate.is_null() {
                continue;
            }
            let string: *mut NSString = msg_send![&*candidate, string];
            if string.is_null() {
                continue;
            }
            let line = (&*string).to_string();
            let line = line.trim();
            if !line.is_empty() {
                lines.push(line.to_string());
            }
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    })
}

#[cfg(not(target_os = "macos"))]
pub fn extract_text(_image_bytes: &[u8]) -> Option<String> {
    None
}

/// Backfills recognized text for captures that lack it (RFC-0021 R3),
/// delegating to the store's lock-safe scan so callers do not own the SQL.
pub fn backfill_missing(
    store: &crate::capture_store::CaptureStore,
    extract: &dyn Fn(&[u8]) -> Option<String>,
) -> crate::capture_store::Result<usize> {
    store.backfill_ocr_text(extract)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT_PNG: &[u8] = include_bytes!("../tests/fixtures/capture-text.png");

    fn captured(png: Vec<u8>) -> crate::capture::Captured {
        crate::capture::Captured {
            scope: crate::capture_store::Scope::Window,
            png,
            w_px: 1200,
            h_px: 260,
            scale: 2.0,
            app: Some("Preview".to_string()),
            title: Some("capture-text".to_string()),
            display_id: Some(1),
            origin_x: 0.0,
            origin_y: 0.0,
            selection: None,
            target_pid: None,
        }
    }

    #[test]
    fn extracts_text_and_saves_capture_even_when_extraction_fails() {
        // On this Mac Vision reads the known fixture in reading order.
        let extracted = extract_text(TEXT_PNG)
            .expect("the fixture carries readable screen text");
        assert!(
            extracted.to_lowercase().contains("invoice 4482"),
            "expected the fixture's text, got {extracted:?}"
        );

        // A capture saved through the live seam carries the text in both the
        // sidecar (the source of truth) and the SQLite row.
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("open");
        let outcome = crate::capture::store_captured(&store, captured(TEXT_PNG.to_vec()))
            .expect("save captured image");
        assert!(outcome.created);
        let saved = store
            .lookup(&outcome.record.capture_id)
            .expect("lookup")
            .expect("record");
        assert_eq!(saved.ocr_text.as_deref(), Some(extracted.as_str()));
        let sidecar = dir
            .path()
            .join(&outcome.record.path)
            .with_extension("json");
        let raw = std::fs::read_to_string(sidecar).expect("read sidecar");
        assert!(raw.contains("ocr_text"), "sidecar carries extracted text");
        assert!(raw.contains("INVOICE 4482"), "sidecar carries the words");

        // Failure (unreadable bytes) still saves the capture, with no text.
        let failed = crate::capture::store_captured(&store, captured(b"not a png".to_vec()))
            .expect("extraction failure must not lose the capture");
        assert!(failed.created);
        let saved_failed = store
            .lookup(&failed.record.capture_id)
            .expect("lookup")
            .expect("record");
        assert_eq!(saved_failed.ocr_text, None);
        let failed_sidecar = dir
            .path()
            .join(&failed.record.path)
            .with_extension("json");
        let failed_raw = std::fs::read_to_string(failed_sidecar).expect("read sidecar");
        assert!(!failed_raw.contains("ocr_text"));
    }
}
