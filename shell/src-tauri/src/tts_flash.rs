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

/// Counts the fused attention nodes in an ONNX model in one streaming read.
///
/// The two patterns are counted together because neither contains the other
/// (`MultiHeadAttention` and `GroupQueryAttention` share no substring), so one
/// pass can count both without a shorter name being counted inside a longer one
/// — halving the bytes read from a 325 MB model (PR #118 review, finding 10).
///
/// The census matches the op-type names anywhere in the file, not only in an
/// `op_type` field, so it over-counts in one direction: an unfused node whose
/// *name* happens to contain `MultiHeadAttention` (an export shape such as
/// `.../MultiHeadAttention/MatMul`) reads as fused-capable. That direction is
/// deliberate and is the same one RFC-0014 §4.3's `strings` census takes: the
/// count can fail to say the switch is idle, but it never hides a model that
/// does carry a fused node. Counting only `op_type` fields would buy the other
/// direction at the price of decoding the graph, which is the load this census
/// exists to avoid (PR #118 review, finding 4).
pub fn fused_attention_nodes(model: &Path) -> io::Result<usize> {
    let needles: Vec<&[u8]> = FUSED_ATTENTION_OPS.iter().map(|op| op.as_bytes()).collect();
    count_occurrences(model, &needles)
}

/// The sentence the load line and the settings row say when the policy has
/// nothing to act on. `None` when the graph carries at least one fused node, so
/// a capable model is not told it is not capable.
pub fn not_used(nodes: usize) -> Option<String> {
    (nodes == 0).then(|| {
        format!("flash attention is not used by this model ({nodes} fused attention nodes)")
    })
}

/// Counts every occurrence of any of `needles` in a file, streaming it once.
///
/// The window is the previous chunk's last `longest - 1` bytes plus the chunk
/// just read, so a match spanning two reads is still seen. A match that lies
/// entirely inside the carry was already counted in the previous window and is
/// skipped; every other match is counted exactly once.
///
/// The skip-past advances by the whole needle, which is only honest while no
/// needle can start inside another needle's match — [`can_start_inside`] is
/// what says so, and the assertion below makes a third op type answer the
/// question instead of quietly losing a count (PR #118 review, finding 4).
fn count_occurrences(model: &Path, needles: &[&[u8]]) -> io::Result<usize> {
    let longest = needles.iter().map(|needle| needle.len()).max().unwrap_or(0);
    debug_assert!(longest > 0, "the census has nothing to count with");
    debug_assert!(
        needles.iter().all(|needle| !needle.is_empty()),
        "an empty needle matches everywhere"
    );
    // The overlap guard belongs to a compile-time constant list, so it runs in
    // every build: a release binary holding a third op type that could start
    // inside another would under-count the census silently, and a count that
    // can lie is the one thing this module exists not to be. Four short byte
    // comparisons are nothing beside the 325 MB read that follows
    // (PR #118 review, finding 4).
    assert!(
        needles.iter().enumerate().all(|(i, outer)| needles
            .iter()
            .enumerate()
            .all(|(j, inside)| i == j || !can_start_inside(inside, outer))),
        "a needle that can start inside another is stepped over by the skip-past"
    );
    let keep = longest - 1;
    let mut file = File::open(model)?;
    let mut chunk = vec![0u8; CHUNK];
    let mut carry: Vec<u8> = Vec::new();
    let mut count = 0;
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            return Ok(count);
        }
        let carried = carry.len();
        let mut window = Vec::with_capacity(carried + read);
        window.extend_from_slice(&carry);
        window.extend_from_slice(&chunk[..read]);
        let mut at = 0;
        while at < window.len() {
            match needles
                .iter()
                .find(|needle| window[at..].starts_with(needle))
            {
                Some(needle) => {
                    if at + needle.len() > carried {
                        count += 1;
                    }
                    at += needle.len();
                }
                None => at += 1,
            }
        }
        let start = window.len().saturating_sub(keep);
        carry.clear();
        carry.extend_from_slice(&window[start..]);
    }
}

/// Whether a match of `inside` can start inside a match of `outer`, which the
/// skip-past in [`count_occurrences`] would step over.
///
/// The only bytes known about that position are `outer`'s, so a needle *can* be
/// hidden there when `outer`'s tail agrees with `inside`'s head for as far as
/// `outer` reaches — which covers a needle that is a substring of another and
/// one whose prefix overlaps another's suffix. Neither happens for the two op
/// types this census counts, which is why the single pass may skip a whole match
/// at a time (PR #118 review, finding 4).
///
/// Offset 0 is checked as well as the offsets strictly inside, because a needle
/// that is a strict prefix of another matches at the *same* start and is the
/// same hazard: the loop takes the first needle in the list that matches and
/// steps past that one's length, so the shorter name is counted in place of the
/// longer one that contains it — a lost count, not a double one. Starting at 1
/// was exactly that blind spot (PR #118 review, finding 2).
fn can_start_inside(inside: &[u8], outer: &[u8]) -> bool {
    (0..outer.len()).any(|at| {
        let shared = (outer.len() - at).min(inside.len());
        outer[at..at + shared] == inside[..shared]
    })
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

    /// The census now counts both op types in one pass, so the carry is sized
    /// for the longer name and a match of the shorter one must still be counted
    /// once — not skipped as "already inside the carry" and not counted twice.
    #[test]
    fn a_shorter_node_name_across_two_reads_is_counted_exactly_once() {
        let mut bytes = vec![b'x'; CHUNK - 4];
        bytes.extend_from_slice(b"MultiHeadAttention");
        bytes.extend_from_slice(&vec![b'y'; CHUNK]);
        bytes.extend_from_slice(b"MultiHeadAttention");
        bytes.extend_from_slice(&vec![b'z'; CHUNK]);
        bytes.extend_from_slice(b"GroupQueryAttention");
        let file = model_with(&bytes);
        assert_eq!(
            fused_attention_nodes(file.path()).unwrap(),
            3,
            "two short names straddling or ending a read, one long name, each once"
        );
    }

    /// The documented direction of the census: it over-counts rather than hides.
    /// An unfused node whose *name* contains an op type reads as capable, and a
    /// model that carries a real fused node is never reported as idle.
    #[test]
    fn the_census_over_counts_a_name_that_merely_contains_an_op_type() {
        let file = model_with(b"graph/encoder/MultiHeadAttention/MatMul");
        assert_eq!(
            fused_attention_nodes(file.path()).unwrap(),
            1,
            "the false-positive direction is deliberate: the count can stay quiet, but it \
             cannot hide a model that does carry a fused node"
        );
    }

    /// The other half of the carry: a name that ends exactly on a read boundary
    /// is counted in the window it ends in, and the next window then finds the
    /// same name *whole* inside the carry — the one case the not-counted-twice
    /// branch exists for (PR #118 review, finding 2).
    #[test]
    fn a_node_name_that_ends_on_a_read_boundary_is_counted_once() {
        assert!(
            FUSED_ATTENTION_OPS
                .iter()
                .any(|op| op.len() > b"MultiHeadAttention".len()),
            "the name only lands whole inside the carry while some shipped op type is longer \
             than MultiHeadAttention; with none, this test would pass while exercising nothing \
             (PR #118 review, finding 5)"
        );
        let mut bytes = vec![b'x'; CHUNK - b"MultiHeadAttention".len()];
        bytes.extend_from_slice(b"MultiHeadAttention");
        bytes.extend_from_slice(&vec![b'y'; CHUNK]);
        let file = model_with(&bytes);
        assert_eq!(
            fused_attention_nodes(file.path()).unwrap(),
            1,
            "counted in the window it ends in, and not again from the carry it sits whole inside"
        );
    }

    /// The skip-past relies on the two op-type names sharing no overlap, so a
    /// third name added later is checked rather than assumed: a name that could
    /// start inside another would be stepped over and never counted
    /// (PR #118 review, finding 4).
    #[test]
    fn no_op_type_can_start_inside_another() {
        let names: Vec<&[u8]> = FUSED_ATTENTION_OPS.iter().map(|op| op.as_bytes()).collect();
        assert!(
            names.iter().enumerate().all(|(i, outer)| names
                .iter()
                .enumerate()
                .all(|(j, inside)| i == j
                    || !can_start_inside(inside, outer))),
            "the shipped op types do not overlap, so one pass may skip a whole match"
        );
        assert!(
            can_start_inside(b"Attention", b"MultiHeadAttention"),
            "a needle that is a substring of another would be missed after the skip-past"
        );
        assert!(
            can_start_inside(b"AttentionQuery", b"GroupQueryAttention"),
            "a needle whose head overlaps another's tail would be missed too"
        );
        assert!(
            can_start_inside(b"MultiHead", b"MultiHeadAttention"),
            "a needle that is a strict prefix of another matches at the same start, which the \
             skip-past steps over just the same (PR #118 review, finding 2)"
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
