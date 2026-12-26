//! CWE-444 evidence: this client and Chromium read the same response heads the
//! same way, except where a difference has a name (BR10's differential
//! oracle). The oracle and the generator are in `oracle/mod.rs`; for longer
//! runs, `cargo run --release --example chromium_explore -- <seed> <count>`.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(clippy::unwrap_used)]

mod oracle;

use oracle::{explore, Stricter, Tally};

#[test]
fn cwe_444_response_heads_read_as_chromium_reads_them() {
    let mut tally = Tally::default();
    for seed in 0..32 {
        explore(seed, 1_000, &mut tally);
    }
    // The comparison has teeth only if both sides of it are reached: plenty of
    // agreement, and every named difference met.
    assert!(tally.agreed > 8_000, "{tally:?}");
    use Stricter as S;
    for why in [
        S::StatusLineSpelling,
        S::CommaContentLength,
        S::UnreadableContentLength,
        S::JunkBeforeStatusLine,
        S::Http09,
        S::CutOffHead,
        S::TransferEncoding,
        S::RedirectBodyRead,
        S::UnaskedProtocolSwitch,
    ] {
        assert!(tally.stricter.contains_key(&why), "{why:?}: {tally:?}");
    }
}
