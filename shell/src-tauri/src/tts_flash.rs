//! What the loaded voice model can use (PRD `kokoro-one-voice` R4, RFC-0014
//! §4.4, §5).
//!
//! `tts.flash_attn` asks ONNX Runtime for its fused-attention policy, but a
//! policy alone accelerates nothing: the fused path is the CPU
//! `MultiHeadAttention` kernel (`multihead_attention.cc.o` calling
//! `flashattn.cpp.o`), and the model the app downloads is an ALBERT graph whose
//! attention is `.../attention/Softmax`. A settings row that showed the switch
//! without that fact would sell a speedup the loaded model cannot deliver, so
//! the graph is counted once per load and the count is what the row and the log
//! say.
//!
//! The count is a byte census of the two op-type names a fused attention node is
//! stored under — the same census RFC-0014 §4.3 records with `strings`, for the
//! same reason: whether a graph can use the fused kernel is a property of the
//! artifact, and building a session to ask it would be a load this does not
//! need. The file is streamed, so counting a 325 MB model costs a buffer and
//! not a copy of the graph.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// The op types ONNX Runtime's fused-attention path is reachable through.
/// `MultiHeadAttention` is the CPU kernel the process-wide switch belongs to;
/// `GroupQueryAttention` is the GPU-side equivalent. A graph with neither has
/// nothing for `tts.flash_attn` to turn on.
pub const FUSED_ATTENTION_OPS: [&str; 2] = ["MultiHeadAttention", "GroupQueryAttention"];

/// How much is read at a time. Large enough that a 325 MB model is ~5,000 reads
/// instead of tens of thousands, small enough that the census does not sit on
/// the model's own memory.
const CHUNK: usize = 64 * 1024;

/// Counts the fused attention nodes in an ONNX model, one pattern at a time.
///
/// The patterns do not overlap each other (`MultiHeadAttention` and
/// `GroupQueryAttention` share no prefix), and each is counted in its own pass
/// so a shorter name can never be counted inside a longer one.
pub fn fused_attention_nodes(model: &Path) -> io::Result<usize> {
    let mut total = 0;
    for op in FUSED_ATTENTION_OPS {
        total += count_occurrences(model, op.as_bytes())?;
    }
    Ok(total)
}

/// The sentence the load line and the settings row say when the policy has
/// nothing to act on. `None` when the graph carries at least one fused node, so
/// a capable model is not told it is not capable.
pub fn not_used(nodes: usize) -> Option<String> {
    (nodes == 0).then(|| {
        format!("flash attention is not used by this model ({nodes} fused attention nodes)")
    })
}

/// Counts every occurrence of `needle` in a file, streaming it.
///
/// The window is the previous chunk's last `needle.len() - 1` bytes plus the
/// chunk just read, so a match spanning two reads is still seen. Every match in
/// the window is counted exactly once: a match starting in the carry cannot be
/// complete inside it (the carry is one byte shorter than the needle), and a
/// match that started in the previous window cannot begin in this carry.
fn count_occurrences(model: &Path, needle: &[u8]) -> io::Result<usize> {
    debug_assert!(!needle.is_empty());
    let keep = needle.len() - 1;
    let mut file = File::open(model)?;
    let mut chunk = vec![0u8; CHUNK];
    let mut carry: Vec<u8> = Vec::new();
    let mut count = 0;
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            return Ok(count);
        }
        let mut window = Vec::with_capacity(carry.len() + read);
        window.extend_from_slice(&carry);
        window.extend_from_slice(&chunk[..read]);
        count += window
            .windows(needle.len())
            .filter(|window| *window == needle)
            .count();
        let start = window.len().saturating_sub(keep);
        carry.clear();
        carry.extend_from_slice(&window[start..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn model_with(bytes: &[u8]) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().expect("temp model");
        file.write_all(bytes).expect("write temp model");
        file.flush().expect("flush temp model");
        file
    }

    /// R4's honest-switch half: a graph that carries a fused attention node is
    /// counted, so the row is not told the model cannot use the policy.
    #[test]
    fn a_graph_with_fused_attention_counts_its_nodes() {
        let file = model_with(
            b"\x08\x07node_multihead_attention\x12\x12MultiHeadAttention\x1a\x03foo\
              \x12\x11GroupQueryAttention",
        );
        assert_eq!(fused_attention_nodes(file.path()).unwrap(), 2);
        assert_eq!(
            not_used(2),
            None,
            "a model with a fused node is not described as unable to use one"
        );
    }

    /// The state the shipped model is in, in miniature: attention that is a
    /// softmax, not a fused node. The switch exists and does nothing here, and
    /// that is what the row has to say.
    #[test]
    fn a_graph_without_fused_attention_says_so() {
        let file = model_with(b"kokoro/encoder/attention/Softmax\nkokoro/attention_add");
        assert_eq!(fused_attention_nodes(file.path()).unwrap(), 0);
        assert_eq!(
            not_used(0).as_deref(),
            Some("flash attention is not used by this model (0 fused attention nodes)"),
            "the sentence is the one the RFC fixes, count included"
        );
    }

    /// The census streams the file, so a node name that straddles a read
    /// boundary must still be counted — once, not twice.
    #[test]
    fn a_node_name_across_two_reads_is_counted_exactly_once() {
        let mut bytes = vec![b'x'; CHUNK - 4];
        bytes.extend_from_slice(b"MultiHeadAttention");
        bytes.extend_from_slice(&vec![b'y'; CHUNK]);
        bytes.extend_from_slice(b"MultiHeadAttention");
        let file = model_with(&bytes);
        assert_eq!(
            fused_attention_nodes(file.path()).unwrap(),
            2,
            "one straddling the first boundary, one at the end"
        );
    }

    #[test]
    fn a_missing_model_is_an_error_and_not_a_zero() {
        let missing = std::path::Path::new("/nonexistent/kokoro-tiny.onnx");
        assert!(
            fused_attention_nodes(missing).is_err(),
            "a model that cannot be read is a failure, never '0 fused nodes'"
        );
    }
}
