//! End-to-end tests for `--explain` on a ground `argument` thesis (#14984).
//! A ground thesis decides determinate with an empty differential proof DAG
//! — ground queries never flow through recall — so the renderer used to emit
//! a single byte while the JSON reported a leader. The SLD chain behind the
//! thesis now renders as an argument (premises → connective → conclusion),
//! exactly like a binding query's, while programs whose ground queries have
//! no SLD proof (plain hypotheses, pure computations) render unchanged.

use std::path::{Path, PathBuf};
use std::process::Command;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("adjcli_rs4e5_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn explain(program: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg("--explain")
        .arg(program)
        .output()
        .expect("run adj-lang-cli");
    assert!(
        out.status.success(),
        "--explain exited non-zero: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn write(dir: &Path, name: &str, src: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, src).unwrap();
    p
}

// A minimal one-premise, one-inference argument with a GROUND thesis query.
// Snapshots are shape-valid 64-hex (the CLI does not byte-verify them;
// adj-verify does).
const GROUND_PROG: &str = "% ground-thesis variant (see #14984)\n\
     argument mini_arg {\n\
     \x20   premise p1 : extracted stress_amplitude(axle, 420) quote \"amp\" at 0 snapshot \"0000000000000000000000000000000000000000000000000000000000000000\" source \"r\" trust authoritative\n\
     \x20   infer s1 : because conclude exceeds_endurance(axle) from p1 quote \"exc\" at 3 snapshot \"0000000000000000000000000000000000000000000000000000000000000000\" source \"r\" trust authoritative\n\
     }\n\
     ? exceeds_endurance(axle)\n";

// ---------------------------------------------------------------------------
// (1) A ground thesis renders its SLD chain, not an empty page.
// ---------------------------------------------------------------------------

#[test]
fn ground_thesis_renders_argument_chain() {
    let dir = scratch("ground");
    let prog = write(&dir, "case.adj", GROUND_PROG);
    let s = explain(&prog);

    // The regression pin: this exact shape used to render 1 byte.
    assert!(s.len() > 1, "renders more than a bare newline: {s:?}");
    assert!(
        s.contains("Argument for exceeds_endurance(axle):"),
        "argument section names the ground thesis: {s:?}"
    );
    assert!(
        s.contains("premise stress_amplitude(axle, 420)"),
        "grounded premise rendered: {s:?}"
    );
    assert!(
        s.contains("exceeds_endurance(axle)  <= inference"),
        "conclusion rendered as an inference step: {s:?}"
    );
}

// ---------------------------------------------------------------------------
// (2) A ground query with no SLD proof still renders no argument section.
// ---------------------------------------------------------------------------

#[test]
fn ground_query_without_proof_renders_no_argument() {
    let dir = scratch("noproof");
    // Pure computation: `dose` is let-bound, not SLD-derivable.
    let prog = write(&dir, "case.adj", "let dose = 5 * 60 / 100\n? dose\n");
    let s = explain(&prog);

    assert!(
        !s.contains("Argument for"),
        "no argument section without an SLD proof: {s:?}"
    );
    assert!(
        s.contains("Derivations:"),
        "derivations-only output preserved: {s:?}"
    );
}

// ---------------------------------------------------------------------------
// (3) Determinism (P4) holds for the new surface.
// ---------------------------------------------------------------------------

#[test]
fn ground_thesis_render_is_deterministic() {
    let dir = scratch("det");
    let prog = write(&dir, "case.adj", GROUND_PROG);
    let first = explain(&prog);
    let second = explain(&prog);
    assert_eq!(first, second, "byte-identical across runs");
}
