/**
 * Annotation layer surface (`?view=annotation`, R4 of
 * `docs/prd/annotate-the-screen.md`).
 *
 * The window this renders in is the shell's second overlay
 * (`shell/src-tauri/src/annotations.rs`): transparent, click-through, above a
 * full-screen app, never key. This component is the empty page that window
 * loads — deliberately nothing but a transparent, non-interactive host, so the
 * desktop shows through it and a press on the layer reaches the app underneath.
 *
 * The ops the sidecar emits are timed and faded in
 * `shell/src-tauri/src/annotations.rs` (`LiveAnnotations`, R6): the window
 * arrives at full alpha, the driver lowers it as the ops reach the end of their
 * lifetime, and hides the layer the moment nothing is left. Painting the
 * shapes themselves on this page is the layer's remaining work; until then the
 * surface renders nothing, which is the honest state of a layer with no
 * annotations on it.
 */
export default function AnnotationLayer() {
  return (
    <div
      data-view="annotation"
      aria-hidden="true"
      className="fixed inset-0 select-none"
      // Click-through at the DOM level too: the window already ignores mouse
      // events (so the whole layer passes presses through), and this keeps a
      // future child from quietly intercepting one if that is ever loosened.
      style={{ pointerEvents: "none", background: "transparent" }}
    />
  );
}
