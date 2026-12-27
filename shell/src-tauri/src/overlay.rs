//! Region-capture overlay (W3, macOS; RFC-0003 §4.2). The Region hotkey opens
//! this transparent, always-on-top window in place of the system picker. The UI
//! drags a rectangle and commits logical viewport coordinates; the Rust side
//! then hides the overlay *before* grabbing pixels, so our own selection chrome
//! is never in the shot (drag → commit → overlay hides → capture).
//!
//! The display is resolved once in [`start`] and remembered in [`OverlayState`]
//! so [`capture_region_commit`] marks the selection on exactly the display the
//! user saw. Multi-monitor picking (F-14) is post-v0: the display under the
//! cursor wins.

use std::sync::Mutex;

use crate::capture::Admitted;

pub const OVERLAY_LABEL: &str = "overlay";

/// A selection smaller than this (logical CSS px) is treated as a stray click,
/// not a region.
const MIN_SELECTION_LOGICAL: f64 = 8.0;

/// How the selection is marked on the stored frame, copied from the overlay the
/// user dragged (DESIGN.md `capture-overlay`): `1.5px solid {colors.primary}`
/// and the `{colors.overlay-dim}` wash outside it.
const OUTLINE_LOGICAL_PX: f64 = 1.5;
const OUTLINE_MIN_PX: u32 = 3;
const SELECTION_OUTLINE_RGBA: [u8; 4] = [0x2b, 0x64, 0xc9, 0xff];
const DIM_RGB: [f64; 3] = [15.0, 22.0, 34.0];
const DIM_ALPHA: f64 = 0.40;

/// The display the overlay was opened on. `w_logical`/`h_logical` are the
/// window's viewport in logical points; `scale` converts those to the native
/// pixels that `capture_image()` returns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayTarget {
    pub monitor_id: u32,
    pub scale: f64,
    pub w_logical: f64,
    pub h_logical: f64,
}

/// Managed like `BrainLink`: `None` when no region session is active.
#[derive(Default)]
pub struct OverlayState(Mutex<Option<OverlayTarget>>);

impl OverlayState {
    pub fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn set(&self, target: Option<OverlayTarget>) {
        match self.0.lock() {
            Ok(mut slot) => *slot = target,
            Err(e) => eprintln!("ruoxi: overlay state poisoned: {e}"),
        }
    }

    #[cfg(target_os = "macos")]
    fn get(&self) -> Option<OverlayTarget> {
        self.0.lock().ok().and_then(|slot| *slot)
    }
}

/// Maps a logical, monitor-relative selection (CSS px in the overlay viewport)
/// onto physical pixels of the captured display bitmap. Edges are rounded,
/// clamped to the bitmap, and the result is rejected when the selection is
/// smaller than [`MIN_SELECTION_LOGICAL`] or falls entirely off-display.
pub fn crop_rect(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    scale: f64,
    img_w: u32,
    img_h: u32,
) -> Option<(u32, u32, u32, u32)> {
    if !(scale.is_finite() && scale > 0.0)
        || !x.is_finite()
        || !y.is_finite()
        || !w.is_finite()
        || !h.is_finite()
    {
        return None;
    }

    let (mut x, mut y, mut w, mut h) = (x, y, w, h);
    if w < 0.0 {
        x += w;
        w = -w;
    }
    if h < 0.0 {
        y += h;
        h = -h;
    }
    if w < MIN_SELECTION_LOGICAL || h < MIN_SELECTION_LOGICAL {
        return None;
    }

    let left = (x * scale).round().clamp(0.0, img_w as f64);
    let top = (y * scale).round().clamp(0.0, img_h as f64);
    let right = ((x + w) * scale).round().clamp(0.0, img_w as f64);
    let bottom = ((y + h) * scale).round().clamp(0.0, img_h as f64);

    let cw = (right - left) as u32;
    let ch = (bottom - top) as u32;
    if cw == 0 || ch == 0 {
        return None;
    }
    Some((left as u32, top as u32, cw, ch))
}

/// The bytes a region capture stores: the whole display frame, not the
/// selection crop. The model reads the frame around the box instead of the box
/// alone (RFC-0003 §4.5), and nothing here depends on a display.
pub fn region_frame_png(image: &xcap::image::RgbaImage) -> Result<(Vec<u8>, u32, u32), String> {
    let (w, h) = (image.width(), image.height());
    let png = crate::capture::encode_png(image.as_raw(), w, h).map_err(|e| e.to_string())?;
    Ok((png, w, h))
}

/// The bytes a region capture stores once its selection is marked: the whole
/// display frame with the selection outlined and everything else dimmed, so the
/// model can tell which part of the screen the user pointed at.
pub fn region_marked_png(
    image: &xcap::image::RgbaImage,
    selection: (u32, u32, u32, u32),
    scale: f64,
) -> Result<(Vec<u8>, u32, u32), String> {
    region_frame_png(&mark_selection(image, selection, scale))
}

/// Draws the capture overlay's own look onto the frame it stores (DESIGN.md
/// `capture-overlay`): the selection left at full brightness and outlined in
/// `{colors.primary}`, everything else dimmed by `{colors.overlay-dim}`. The
/// model then reads the whole screen *and* which part of it was boxed.
///
/// `selection` is `(x, y, w, h)` in physical bitmap pixels, as [`crop_rect`]
/// returns it; `scale` is the display's backing-store factor, used to keep the
/// outline the same physical width the user saw.
pub fn mark_selection(
    image: &xcap::image::RgbaImage,
    selection: (u32, u32, u32, u32),
    scale: f64,
) -> xcap::image::RgbaImage {
    let (w, h) = (image.width(), image.height());
    let mut marked = image.clone();

    let (x, y, sw, sh) = selection;
    let left = x.min(w);
    let top = y.min(h);
    let right = x.saturating_add(sw).min(w);
    let bottom = y.saturating_add(sh).min(h);
    if right <= left || bottom <= top {
        return marked;
    }

    // The outline hugs the outside of the rectangle, so no selected pixel is
    // covered by it, and its width is the 1.5 logical px the overlay draws.
    let border = selection_outline_px(scale);
    let outer_left = left.saturating_sub(border);
    let outer_top = top.saturating_sub(border);
    let outer_right = right.saturating_add(border).min(w);
    let outer_bottom = bottom.saturating_add(border).min(h);

    for (px, py, pixel) in marked.enumerate_pixels_mut() {
        if px >= left && px < right && py >= top && py < bottom {
            continue;
        }
        if px >= outer_left && px < outer_right && py >= outer_top && py < outer_bottom {
            *pixel = xcap::image::Rgba(SELECTION_OUTLINE_RGBA);
        } else {
            *pixel = xcap::image::Rgba([
                dim_channel(pixel[0], DIM_RGB[0]),
                dim_channel(pixel[1], DIM_RGB[1]),
                dim_channel(pixel[2], DIM_RGB[2]),
                pixel[3],
            ]);
        }
    }
    marked
}

/// The outline width a display at `scale` gets, in physical pixels. It is the
/// overlay's 1.5 logical px, floored at [`OUTLINE_MIN_PX`]: RFC-0003 §4.5
/// downscales the frame to a 1568 px edge before the model sees it, and a
/// thinner line resamples away there.
pub fn selection_outline_px(scale: f64) -> u32 {
    let scaled = (OUTLINE_LOGICAL_PX * scale).round();
    if scaled.is_finite() && scaled >= OUTLINE_MIN_PX as f64 {
        scaled as u32
    } else {
        OUTLINE_MIN_PX
    }
}

/// `{colors.overlay-dim}` — `rgba(15, 22, 34, 0.40)` — composited onto a pixel
/// of the frame. The alpha is already baked into the image, so only the colour
/// channels move.
fn dim_channel(value: u8, base: f64) -> u8 {
    let kept = 1.0 - DIM_ALPHA;
    (value as f64 * kept + base * DIM_ALPHA).round() as u8
}

/// Opens the overlay on the display under the cursor, falling back to focusing
/// an existing overlay window. The target is stored before the window is shown
/// so a commit racing the drag already finds it.
#[cfg(target_os = "macos")]
pub fn start(app: &tauri::AppHandle, _admitted: &Admitted) -> Result<(), String> {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    if let Some(win) = app.get_webview_window(OVERLAY_LABEL) {
        // Ordering, level and collection behavior belong to raise_above_fullscreen:
        // Tauri's show()/set_always_on_top/set_visible_on_all_workspaces would
        // order the window in or re-tag the Space before our behavior is set.
        crate::panel::raise_above_fullscreen(app, &win, "overlay", None);
        eprintln!("ruoxi: overlay re-shown (existing window)");
        let _ = win.set_focus();
        return Ok(());
    }

    let (cx, cy) = crate::capture::cursor_point();
    let monitor =
        xcap::Monitor::from_point(cx, cy).map_err(|e| format!("overlay: no display: {e}"))?;
    let scale = monitor.scale_factor().map_err(|e| e.to_string())? as f64;
    let monitor_id = monitor.id().map_err(|e| e.to_string())?;

    // `Monitor` geometry comes from macOS `CGDisplayBounds`, so x/y/width/height
    // are already logical points; the backing store is `* scale` and that is
    // what `capture_image()` below returns. The window takes the same logical
    // points, which keeps a Retina display fully covered.
    let x_logical = monitor.x().map_err(|e| e.to_string())? as f64;
    let y_logical = monitor.y().map_err(|e| e.to_string())? as f64;
    let w_logical = monitor.width().map_err(|e| e.to_string())? as f64;
    let h_logical = monitor.height().map_err(|e| e.to_string())? as f64;

    let state = app.state::<OverlayState>();
    state.set(Some(OverlayTarget {
        monitor_id,
        scale,
        w_logical,
        h_logical,
    }));

    let built = WebviewWindowBuilder::new(
        app,
        OVERLAY_LABEL,
        WebviewUrl::App("index.html?view=overlay".into()),
    )
    .title("Ruoxi region")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(false)
    .position(x_logical, y_logical)
    .inner_size(w_logical, h_logical)
    .visible(true)
    .focused(true)
    .build();

    match built {
        Ok(win) => {
            // Ordering, level and collection behavior belong to raise_above_fullscreen.
            crate::panel::raise_above_fullscreen(app, &win, "overlay", None);
            eprintln!("ruoxi: overlay built");
            let _ = win.set_focus();
            Ok(())
        }
        Err(e) => {
            state.set(None);
            Err(format!("overlay: window build failed: {e}"))
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &tauri::AppHandle, _admitted: &Admitted) -> Result<(), String> {
    Err("overlay: unsupported on this platform".to_string())
}

/// Destroys the overlay window (it is rebuilt on the next Region hotkey) and
/// forgets the target.
#[tauri::command]
pub fn overlay_cancel(app: tauri::AppHandle) {
    use tauri::Manager;
    dismiss(&app);
    app.state::<OverlayState>().set(None);
}

/// What a refused region open or commit does besides returning the words: raise
/// the one note carrying the refusal's words, and (for a commit) dismiss the
/// overlay and forget the target so the next drag starts clean. The callbacks
/// are values so a test observes all three without a window server
/// (RFC-0017 §4.2, R2).
fn on_refusal(
    refusal: crate::capture::CaptureRefusal,
    note: &dyn Fn(crate::capture::CaptureRefusal),
    dismiss_overlay: &dyn Fn(),
    clear_target: &dyn Fn(),
) -> String {
    note(refusal);
    dismiss_overlay();
    clear_target();
    refusal.words().to_string()
}

#[tauri::command]
pub fn start_region_capture(app: tauri::AppHandle) -> Result<(), String> {
    // The box is opened at the gesture, so the switch is read here rather than
    // when the window was built: a paused drag never begins (RFC-0017 §4.2).
    match crate::capture::admit(&crate::settings::load(&app)) {
        Ok(admitted) => start(&app, &admitted),
        Err(refusal) => Err(on_refusal(
            refusal,
            &|r| crate::capture_note::show(&app, r),
            &|| {},
            &|| {},
        )),
    }
}

/// Commits a drag: the overlay is hidden first, then the display is captured at
/// native resolution, stored whole, and surfaced in the panel. Any failure still
/// leaves no overlay behind.
#[cfg(target_os = "macos")]
#[tauri::command]
pub async fn capture_region_commit(
    app: tauri::AppHandle,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<(), String> {
    use tauri::Manager;

    // The commit is the third gesture that takes a bitmap, and it is its own IPC
    // rather than the worker's: a switch flipped mid-drag is read here, so the
    // frame the person is drawing over is never grabbed (RFC-0017 §4.2).
    let admitted = match crate::capture::admit(&crate::settings::load(&app)) {
        Ok(admitted) => admitted,
        Err(refusal) => {
            return Err(on_refusal(
                refusal,
                &|r| crate::capture_note::show(&app, r),
                &|| dismiss(&app),
                &|| app.state::<OverlayState>().set(None),
            ));
        }
    };

    dismiss(&app);
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;

    let result = commit(&app, &admitted, x, y, w, h);
    app.state::<OverlayState>().set(None);
    match result {
        Ok(()) => Ok(()),
        Err(e) => {
            dismiss(&app);
            Err(e)
        }
    }
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub async fn capture_region_commit(
    _app: tauri::AppHandle,
    _x: f64,
    _y: f64,
    _w: f64,
    _h: f64,
) -> Result<(), String> {
    Err("overlay: unsupported on this platform".to_string())
}

#[cfg(target_os = "macos")]
fn commit(
    app: &tauri::AppHandle,
    _admitted: &Admitted,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<(), String> {
    use tauri::Manager;

    let target = app
        .state::<OverlayState>()
        .get()
        .ok_or_else(|| "overlay: no active region session".to_string())?;

    let monitor = monitor_by_id(target.monitor_id).or_else(|| {
        let (cx, cy) = crate::capture::cursor_point();
        xcap::Monitor::from_point(cx, cy).ok()
    });
    let monitor = monitor.ok_or_else(|| "overlay: display unavailable".to_string())?;

    let image = monitor
        .capture_image()
        .map_err(|e| format!("overlay: capture failed: {e}"))?;

    // The selection still decides whether this was a real drag (a stray click
    // is rejected here) and where the panel anchors; what is stored is the
    // whole frame with that selection marked, so the model keeps the context
    // around the box and knows what was boxed (RFC-0003 §4.5).
    let (sx, sy, sw, sh) = crop_rect(x, y, w, h, target.scale, image.width(), image.height())
        .ok_or_else(|| "overlay: selection too small or off-display".to_string())?;

    let (png, w_px, h_px) = region_marked_png(&image, (sx, sy, sw, sh), target.scale)?;
    eprintln!(
        "ruoxi: region {sw}x{sh} at {sx},{sy} marked on the whole display {w_px}x{h_px}"
    );

    // The stored image is the whole display frame, so its origin in CG global
    // logical points is the monitor's own origin; the selection rect (physical
    // pixels inside that frame) is what the panel anchors beside, and what the
    // context row names. Adding `x`/`y` here would count the selection twice
    // once `CurrentCapture::cg_rect` offsets it by the selection.
    let origin = (
        monitor.x().map(|v| v as f64).unwrap_or(0.0),
        monitor.y().map(|v| v as f64).unwrap_or(0.0),
    );

    // Hit-test the committed box against the windows on screen now that the
    // overlay is gone, so a box over a background window or on another display
    // names the window the person actually boxed rather than the window that
    // happened to be focused when the overlay opened.
    let (window_app, window_title) = crate::capture::region_context_in_rect(
        &crate::capture::windows().unwrap_or_default(),
        std::process::id(),
        (
            origin.0 + f64::from(sx) / target.scale,
            origin.1 + f64::from(sy) / target.scale,
            f64::from(sw) / target.scale,
            f64::from(sh) / target.scale,
        ),
    );

    let captured = crate::capture::Captured {
        scope: crate::capture_store::Scope::Region,
        png,
        w_px,
        h_px,
        scale: target.scale as f32,
        app: window_app,
        title: window_title,
        display_id: Some(target.monitor_id),
        origin_x: origin.0,
        origin_y: origin.1,
        // The stored image is the whole display, so the rect is the only
        // record of what the user boxed (RFC-0003 §4.5); the timeline
        // thumbnail crops back to it.
        selection: Some(crate::capture_store::Selection {
            x: i64::from(sx),
            y: i64::from(sy),
            w: i64::from(sw),
            h: i64::from(sh),
        }),
        // The overlay boxes a rect out of a display frame; there is no single
        // window behind it, so it has no pid to address.
        target_pid: None,
    };

    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("overlay: app data dir: {e}"))?;
    let store = crate::capture_store::CaptureStore::open(&data_dir).map_err(|e| e.to_string())?;
    // A region capture is an insert like any other: it trims to the retention
    // policy the person configured, read now rather than at app start.
    store.set_policy(crate::settings::load(app).retention_policy());
    let crate::capture_store::InsertOutcome { record, trimmed, .. } =
        crate::capture::store_captured(&store, captured).map_err(|e| e.to_string())?;
    // A region capture trims like any other insert, so it raises the same
    // last-trim line the worker does: one report, one place to say it.
    crate::tray::note_trim(app, &trimmed);
    // And it grows today, so the forget line re-reads the count the same way.
    crate::tray::refresh_forget_line(app);

    // Scope the panel to this capture before the raise reads it, mirroring the
    // capture worker: show-before-set raced the display placement.
    crate::ask::set_current_capture(&record, origin);
    crate::panel::show(app);
    crate::emit_capture(app, &record, origin);
    Ok(())
}

#[cfg(target_os = "macos")]
fn dismiss(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(win) = app.get_webview_window(OVERLAY_LABEL) {
        if let Err(e) = win.hide() {
            eprintln!("ruoxi: overlay hide failed: {e}");
        }
        if let Err(close_err) = win.close() {
            if let Err(destroy_err) = win.destroy() {
                eprintln!("ruoxi: overlay close failed ({close_err}), destroy failed: {destroy_err}");
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn dismiss(_app: &tauri::AppHandle) {}

#[cfg(target_os = "macos")]
fn monitor_by_id(id: u32) -> Option<xcap::Monitor> {
    xcap::Monitor::all()
        .ok()?
        .into_iter()
        .find(|m| m.id().ok() == Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decodes an encoded frame back into `(width, height, rgba)` so a test can
    /// read the pixels the store would have written.
    fn decode_rgba(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .expect("png header");
        let mut buf = vec![0; reader.output_buffer_size().expect("png frame size")];
        let info = reader.next_frame(&mut buf).expect("png frame");
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    }

    #[test]
    fn region_keeps_the_whole_display() {
        // A 40x30 display whose selection would be 10x8 at (5,5): cropping it
        // would drop both marked corners, so they prove the frame survived.
        let dark = xcap::image::Rgba([30, 30, 30, 255]);
        let mut image = xcap::image::RgbaImage::from_pixel(40, 30, dark);
        image.put_pixel(0, 0, xcap::image::Rgba([255, 0, 0, 255]));
        image.put_pixel(39, 29, xcap::image::Rgba([0, 255, 0, 255]));
        assert!(crop_rect(5.0, 5.0, 10.0, 8.0, 1.0, 40, 30).is_some());

        let (png, w, h) = region_frame_png(&image).expect("the frame encodes");
        assert_eq!((w, h), (40, 30));

        let (decoded_w, decoded_h, rgba) = decode_rgba(&png);
        assert_eq!((decoded_w, decoded_h), (40, 30));
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255], "top-left corner kept");
        let bottom_right = ((29 * 40 + 39) * 4) as usize;
        assert_eq!(
            &rgba[bottom_right..bottom_right + 4],
            &[0, 255, 0, 255],
            "bottom-right corner kept"
        );
    }

    #[test]
    fn selection_is_marked_and_the_rest_dimmed() {
        // A flat 40x30 display with a 20x10 selection at (10,10). The outline
        // sits outside the rectangle, so the selected pixels keep their colour.
        let flat = xcap::image::Rgba([200, 200, 200, 255]);
        let image = xcap::image::RgbaImage::from_pixel(40, 30, flat);
        let selection = (10, 10, 20, 10);

        let (png, w, h) = region_marked_png(&image, selection, 1.0).expect("the frame encodes");
        assert_eq!((w, h), (40, 30), "the whole frame is still stored");

        let (dw, dh, rgba) = decode_rgba(&png);
        assert_eq!((dw, dh), (40, 30));
        let at = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * dw + x) * 4) as usize;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };

        // The selection itself is untouched: the user's pixels stay readable.
        assert_eq!(at(20, 15), [200, 200, 200, 255], "inside the selection");
        assert_eq!(at(10, 15), [200, 200, 200, 255], "the selection's first column");

        // Its edge is outlined on all four sides, in the design system's
        // selection colour (DESIGN.md capture-overlay), and the outline is
        // thicker than one pixel so the RFC-0003 §4.5 downscale keeps it.
        let border = [0x2b, 0x64, 0xc9, 0xff];
        assert_eq!(at(9, 15), border, "left edge outlined");
        assert_eq!(at(30, 15), border, "right edge outlined");
        assert_eq!(at(20, 9), border, "top edge outlined");
        assert_eq!(at(20, 20), border, "bottom edge outlined");
        assert_eq!(at(7, 15), border, "the outline is three pixels wide");

        // Everything outside is dimmed, uniformly, and stays opaque.
        let dimmed = at(0, 0);
        assert_eq!(dimmed, at(39, 29), "the dim is uniform");
        assert!(dimmed[0] < 190, "the outside field is darker: {dimmed:?}");
        assert_eq!(dimmed[3], 255, "the frame stays opaque");
        assert_eq!(at(6, 15), dimmed, "just past the outline the field is dim");
    }

    #[test]
    fn a_refused_region_raises_one_note_and_a_refused_commit_also_dismisses() {
        use std::cell::Cell;
        let refusal = crate::capture::CaptureRefusal::Paused;
        let notes = Cell::new(0);
        let dismissed = Cell::new(0);
        let cleared = Cell::new(0);

        let words = on_refusal(
            refusal,
            &|r| {
                assert_eq!(r, refusal);
                notes.set(notes.get() + 1);
            },
            &|| {},
            &|| {},
        );
        assert_eq!(words, crate::capture::PAUSED_WORDS);
        assert_eq!((notes.get(), dismissed.get(), cleared.get()), (1, 0, 0));

        let words = on_refusal(
            refusal,
            &|r| {
                assert_eq!(r, refusal);
                notes.set(notes.get() + 1);
            },
            &|| dismissed.set(dismissed.get() + 1),
            &|| cleared.set(cleared.get() + 1),
        );
        assert_eq!(words, crate::capture::PAUSED_WORDS);
        assert_eq!((notes.get(), dismissed.get(), cleared.get()), (2, 1, 1));
    }

    #[test]
    fn crop_scales_logical_to_physical() {
        assert_eq!(
            crop_rect(10.0, 20.0, 100.0, 50.0, 2.0, 800, 600),
            Some((20, 40, 200, 100))
        );
    }

    #[test]
    fn crop_rounds_fractional_edges() {
        assert_eq!(
            crop_rect(1.0, 1.0, 10.0, 10.0, 1.5, 100, 100),
            Some((2, 2, 15, 15))
        );
    }

    #[test]
    fn crop_clamps_to_the_bitmap() {
        assert_eq!(
            crop_rect(-50.0, -50.0, 1000.0, 1000.0, 1.0, 500, 400),
            Some((0, 0, 500, 400))
        );
    }

    #[test]
    fn crop_rejects_tiny_selections() {
        assert_eq!(crop_rect(10.0, 10.0, 7.9, 50.0, 2.0, 800, 600), None);
        assert_eq!(crop_rect(10.0, 10.0, 50.0, 7.9, 2.0, 800, 600), None);
    }

    #[test]
    fn crop_rejects_off_display_and_degenerate() {
        assert_eq!(crop_rect(2000.0, 10.0, 100.0, 100.0, 1.0, 500, 500), None);
        assert_eq!(crop_rect(10.0, 10.0, 0.0, 0.0, 1.0, 500, 500), None);
        assert_eq!(crop_rect(10.0, 10.0, 100.0, 100.0, 0.0, 500, 500), None);
    }

    #[test]
    fn crop_normalizes_reverse_drags() {
        let forward = crop_rect(10.0, 20.0, 100.0, 50.0, 2.0, 800, 600);
        let reverse = crop_rect(110.0, 70.0, -100.0, -50.0, 2.0, 800, 600);
        assert_eq!(forward, reverse);
        assert_eq!(forward, Some((20, 40, 200, 100)));
    }
}
