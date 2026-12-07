//! Full-size versions of the reviewers' proofs of concept, release builds
//! only (a debug build is 10-50x slower and the timings would be
//! meaningless).  Every shape runs in its own process (`examples/worst_case`)
//! so that its `VmHWM` high-water mark belongs to it alone, and must stay
//! within the envelope below, whether the builder accepts or refuses it.
//!
//! Linux only: the high-water mark is read from `/proc/self/status`, which
//! no other platform has.  Elsewhere this file compiles to nothing and the
//! envelope is not checked (the debug-build tests of the same limits, in
//! `hostile_round3.rs`, run everywhere).
//!
//! Run with `cargo test --release -p hnl-builder --test hostile_release`.

#![cfg(all(not(debug_assertions), target_os = "linux"))]

use std::path::PathBuf;
use std::process::Command;

/// Wall-clock ceiling per shape, seconds.
const MAX_SECS: f64 = 2.0;
/// Memory ceiling per shape, KiB (256 MiB).
const MAX_KB: u64 = 256 * 1024;
/// Documented ceiling for the shapes that raise every limit to its hard
/// ceiling: measured 255 MB at most (a flat design that fills the format's
/// whole 128 MiB flatten budget), which is the edge of the default
/// envelope, so they get a little more room.
const RAISED_KB: u64 = 288 * 1024;
/// ... and their time ceiling.
const RAISED_SECS: f64 = 2.5;

fn example() -> PathBuf {
    let exe = std::env::current_exe().expect("current_exe");
    let target = exe
        .parent()
        .and_then(|p| p.parent())
        .expect("target dir")
        .to_path_buf();
    target.join("examples").join("worst_case")
}

fn field<'a>(line: &'a str, key: &str) -> &'a str {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix(key))
        .unwrap_or("")
}

/// Shapes run one at a time: timings are meaningless under CPU contention.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn shape_with(args: &[&str]) -> (String, f64, u64) {
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let out = Command::new(example())
        .args(args)
        .output()
        .expect("run worst_case example");
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let line = text.lines().next().unwrap_or("").to_string();
    assert!(
        line.starts_with("shape="),
        "bad output for {args:?}: {text}"
    );
    let verdict = field(&line, "verdict=").to_string();
    let secs: f64 = field(&line, "secs=").parse().expect("secs");
    let kb: u64 = field(&line, "hwm_kb=").parse().expect("hwm");
    (verdict, secs, kb)
}

fn shape(name: &str) -> (String, f64, u64) {
    shape_with(&[name])
}

/// `why` is `"ok"` or a fragment of the refusal message: the typed error is
/// part of the contract, not just "some error".
fn check(name: &str, why: &str) {
    let (verdict, secs, kb) = shape(name);
    if why == "ok" {
        assert_eq!(verdict, "ok", "{name}");
    } else {
        assert!(
            verdict.starts_with("refused:") && verdict.contains(why),
            "{name}: expected a refusal mentioning {why:?}, got {verdict}"
        );
    }
    assert!(secs <= MAX_SECS, "{name}: {secs}s exceeds {MAX_SECS}s");
    assert!(kb <= MAX_KB, "{name}: {kb} KiB exceeds {MAX_KB} KiB");
}

#[test]
fn accepted_shapes_fit_the_envelope() {
    for s in [
        "wires_250k",
        "cells_100k",
        "regfile_512x32",
        "mux_flat_max",
        "ports_61x4096",
        "modules_4096",
        "ports_99k_instance",
        "ports_150k_instance",
        "long_names",
        "deep_chain_63",
        "unused_plus_amplified",
        "name_clash_amplified",
        "long_prefix_amplified",
        "work_max",
        "builder_ids_1m",
    ] {
        check(s, "ok");
    }
}

#[test]
fn refused_shapes_are_refused_inside_the_envelope() {
    for (s, why) in [
        ("fanout_outputs", "bytes_stored"),
        ("empty_instances", "100000_cells"),
        ("gather_instances", "100000_cells"),
        ("wide_instance_outputs", "250000_nets"),
        ("hier_doubling", "100000_cells"),
        ("total_bits", "net_bits_over_all_modules"),
        ("long_name_wires", "bytes_stored"),
        ("and4_100k", "bytes_stored"),
        ("work_amp", "5000000_steps"),
    ] {
        check(s, why);
    }
}

/// Review round 2, HIGH 1: instance pins (input and output) are charged to
/// the storage ledger.  These took 1.5 to 2.5 GB and 4.5 to 20 s.
#[test]
fn round2_high1_pin_storms_are_refused_inside_the_envelope() {
    for s in ["pins_mem_100", "pins_mem_4096", "output_pins_mem"] {
        check(s, "bytes_stored");
    }
}

/// Review round 2, HIGH 2: sibling modules share one budget.  These took
/// 963 MB / 7 s, 890 MB and 319 MB / 3.1 s.
#[test]
fn round2_high2_sibling_modules_share_one_budget() {
    for s in ["multi_cells", "multi_empty_inst", "multi_wires"] {
        check(s, "bytes_stored");
    }
}

/// Review round 2, MEDIUM: what `flatten()` would refuse, the builder
/// refuses first, with a typed error; and the INFO item on module counts.
#[test]
fn round2_medium_unflattenable_designs_are_refused_early() {
    check("deep_chain_100", "deeper_than_64_levels");
    check("bits_amp", "flattening_would_need_more_than");
    check("mods_4097", "4096_modules");
}

/// The limits are tight: one step past the largest accepted flat design is
/// refused, and the largest accepted one really is accepted (so the flat
/// ledger neither over- nor under-states `flatten()` for a flat design:
/// `finish()` would have reported `Unflattenable` if it under-stated).
#[test]
fn the_flat_byte_limit_is_exact_for_flat_designs() {
    let (ok, _, _) = shape_with(&["mux_flat_max", "70849"]);
    assert_eq!(ok, "ok");
    let (no, secs, kb) = shape_with(&["mux_flat_max", "70850"]);
    assert!(no.contains("flattening_would_need_more_than"), "{no}");
    assert!(secs <= MAX_SECS && kb <= MAX_KB);
    // with the limit raised to the format's own ceiling, the builder's
    // verdict flips exactly where `flatten()`'s does: 90 687 cells flatten
    // (`Ok` means `flatten()` was run and succeeded) ...
    let (ok, _, _) = shape_with(&["cells_raised", "90687"]);
    assert_eq!(ok, "ok");
    // ... and 90 688 are refused by the ledger, not by `flatten()`.
    let (no, _, _) = shape_with(&["cells_raised", "90688"]);
    assert!(no.contains("flattening_would_need_more_than"), "{no}");
}

/// Not defaults: a caller who raises every limit to its hard ceiling gets
/// the largest netlists that can still be flattened at all, and pays for
/// them.  The README quotes these figures; this test pins them.
#[test]
fn raised_to_ceiling_shapes_stay_under_the_documented_figure() {
    for s in ["wires_raised", "cells_raised", "raised_both_ledgers"] {
        let (verdict, secs, kb) = shape(s);
        assert_eq!(verdict, "ok", "{s}");
        assert!(secs <= RAISED_SECS, "{s}: {secs}s");
        assert!(
            kb <= RAISED_KB,
            "{s}: {kb} KiB exceeds the documented figure"
        );
    }
}

/// The list in the example and the lists here must not drift apart: every
/// shape the example knows is asserted by some test above.
#[test]
fn every_shape_is_covered() {
    let out = Command::new(example())
        .arg("list")
        .output()
        .expect("run worst_case example");
    let listed = String::from_utf8_lossy(&out.stdout).to_string();
    let here = [
        "wires_250k",
        "cells_100k",
        "regfile_512x32",
        "mux_flat_max",
        "ports_61x4096",
        "modules_4096",
        "ports_99k_instance",
        "ports_150k_instance",
        "long_names",
        "deep_chain_63",
        "unused_plus_amplified",
        "name_clash_amplified",
        "long_prefix_amplified",
        "work_max",
        "builder_ids_1m",
        "fanout_outputs",
        "empty_instances",
        "gather_instances",
        "wide_instance_outputs",
        "hier_doubling",
        "total_bits",
        "long_name_wires",
        "and4_100k",
        "work_amp",
        "pins_mem_100",
        "pins_mem_4096",
        "output_pins_mem",
        "multi_cells",
        "multi_empty_inst",
        "multi_wires",
        "deep_chain_100",
        "bits_amp",
        "mods_4097",
        "wires_raised",
        "cells_raised",
        "raised_both_ledgers",
    ];
    let mut listed: Vec<&str> = listed.lines().collect();
    let mut here = here.to_vec();
    listed.sort_unstable();
    here.sort_unstable();
    assert_eq!(listed, here);
}
