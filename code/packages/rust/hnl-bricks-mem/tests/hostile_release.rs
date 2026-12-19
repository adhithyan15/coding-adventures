//! Full-size versions of the reviewers' proofs of concept, release builds
//! only (a debug build is 10-50x slower and the timings would be
//! meaningless).  Every shape runs in its own process (`examples/bricks_mem_worst_case`)
//! so that its `VmHWM` high-water mark belongs to it alone, and must stay
//! within the envelope below, whether the builder accepts or refuses it.
//!
//! Linux only: the high-water mark is read from `/proc/self/status`, which
//! no other platform has.  Elsewhere this file compiles to nothing and the
//! envelope is not checked (the debug-build tests of the same limits, in
//! `hostile_round3.rs`, run everywhere).
//!
//! Run with `cargo test --release -p hnl-bricks-mem --test hostile_release`.

#![cfg(all(not(debug_assertions), target_os = "linux"))]

use std::path::PathBuf;
use std::process::Command;

/// Wall-clock ceiling per shape, seconds.
const MAX_SECS: f64 = 2.0;
/// Memory ceiling per shape with the DEFAULT limits, KiB: 230 MiB.  The bar
/// is 256 MB; the defaults are calibrated so that the worst case found
/// (`combined_worst`: both ledgers full at once, measured 209 MiB) leaves
/// headroom under it, and this threshold is what keeps it that way.
const MAX_KB: u64 = 230 * 1024;
/// Ceiling for the shapes that raise every limit to its hard ceiling: the
/// bar itself, 256 MiB (measured: 223 MiB at most, `combined_worst_raised`).
const RAISED_KB: u64 = 256 * 1024;
/// ... and their time ceiling.
const RAISED_SECS: f64 = 2.0;

/// Where `cargo build --release --example bricks_mem_worst_case` put the example.
///
/// The name is crate-unique on purpose.  Every package of the workspace
/// writes its examples into the ONE shared `<target>/release/examples/`
/// directory, and `cargo test` builds a package's examples too.  When this
/// example was called plain `worst_case`, three other crates
/// (`gate-netlist-format`, `hnl-aig`, `hnl-flat`) had an example of the same
/// name, and whichever was built last owned the file: a CI shard that tested
/// `hnl-aig` next to this crate ran `hnl-aig`'s binary here, which printed
/// nothing for this crate's shape names.  (Lesson:
/// examples-a-test-runs-by-path-need-a-workspace-unique-name.)
///
/// Examples always land in `<profile>/examples/`, but where this TEST binary
/// lives depends on the Cargo version:
///
/// ```text
///   old layout:  <target>/release/deps/hostile_release-<hash>
///   new layout:  <target>/release/build/hnl-builder/<hash>/out/hostile_release-<hash>
///                (Cargo 1.100 build-dir layout, used on CI)
/// ```
///
/// So instead of climbing a fixed number of directories we walk up from the
/// test binary to the nearest `release` directory (the profile directory,
/// which both layouts pass through) and use its `examples/bricks_mem_worst_case`.  The
/// walk stops there: a stray `examples/bricks_mem_worst_case` higher up the disk is
/// never picked.  (Lesson:
/// tests-that-locate-cargo-emit-output-must-not-hard-code-target-release.)
fn example() -> PathBuf {
    let exe = std::env::current_exe().expect("current_exe");
    let profile = exe
        .ancestors()
        .skip(1)
        .find(|dir| dir.file_name().is_some_and(|name| name == "release"))
        .unwrap_or_else(|| panic!("no `release` directory above {}", exe.display()));
    let path = profile.join("examples").join("bricks_mem_worst_case");
    assert!(
        path.is_file(),
        "{} is missing; run `cargo build --release --example bricks_mem_worst_case` first",
        path.display()
    );
    path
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
        .expect("run bricks_mem_worst_case example");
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
        "ports_max_instance",
        "long_names",
        "deep_chain_63",
        "unused_plus_amplified",
        "name_clash_amplified",
        "long_prefix_amplified",
        "work_max",
        "builder_ids_1m",
        "combined_worst",
    ] {
        check(s, "ok");
    }
}

#[test]
fn refused_shapes_are_refused_inside_the_envelope() {
    for (s, why) in [
        ("fanout_outputs", "bytes_stored"),
        ("empty_instances", "100000_cells"),
        ("gather_instances", "bytes_stored"),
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

/// Review round 3, MEDIUM: the reviewer's combined probe, verbatim.  The
/// storage ledger under-charged one-port instances by 11% and the flat
/// ledger under-charged colliding names by 21%; together the design was
/// accepted at 259 MB with the default limits and 318 MB with every limit
/// raised.  The storage filler alone is now refused two thirds of the way.
#[test]
fn round3_combined_probe_is_refused() {
    check("review3_combined", "bytes_stored");
    check("review3_combined_raised", "bytes_stored");
}

/// The combined worst case at its exact accept boundary: the storage
/// ledger full of the filler whose real memory is closest to its charge,
/// and the flat ledger full of colliding names, in one process.
///
/// `check` above already holds `combined_worst` to 230 MiB.  Here: the
/// sizes really are the boundary (one more of either is refused, by the
/// ledger it belongs to), so no larger design of this kind exists.
#[test]
fn the_combined_worst_case_sits_on_both_boundaries() {
    // default limits: 33 521 filler instances, 195 towers
    let (v, _, _) = shape_with(&["combined_worst", "33522", "195"]);
    assert!(v.contains("bytes_stored"), "{v}");
    let (v, _, _) = shape_with(&["combined_worst", "32521", "196"]);
    assert!(v.contains("flattening_would_need_more_than"), "{v}");
    // every limit at its ceiling: 35 917 and 208
    let (v, secs, kb) = shape("combined_worst_raised");
    assert_eq!(v, "ok");
    assert!(secs <= RAISED_SECS, "{secs}s");
    assert!(kb <= RAISED_KB, "{kb} KiB");
    let (v, _, _) = shape_with(&["combined_worst_raised", "35918", "208"]);
    assert!(v.contains("bytes_stored"), "{v}");
    let (v, _, _) = shape_with(&["combined_worst_raised", "34917", "209"]);
    assert!(v.contains("flattening_would_need_more_than"), "{v}");
}

/// Review round 3, (a): the storage cost model is an upper bound of real
/// memory.  Each `fill_*` shape fills the storage ledger to the brim with
/// the stored thing that has the most allocator overhead per charged byte
/// (one-port instances were at 1.11 times their charge, one-pin cells on
/// one net at 1.16), in modules nobody instantiates.  The WHOLE process,
/// allocator, binary and stack included, must stay under what was charged.
#[test]
fn round3_real_memory_never_exceeds_the_storage_charge() {
    for (s, why) in [
        ("fill_one_port", "ok"),
        ("fill_long_ports", "ok"),
        ("fill_long_names", "ok"),
        ("fill_tiny_modules", "ok"),
        ("fill_const_same", "failed_validation"),
    ] {
        check(s, why);
        let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let out = Command::new(example()).arg(s).output().expect("run");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let kb: u64 = field(&text, "hwm_kb=").parse().expect("hwm");
        let stored: u64 = field(&text, "stored=").parse().expect("stored");
        assert!(stored > 50 << 20, "{s}: the ledger was filled ({stored})");
        assert!(
            kb * 1024 <= stored,
            "{s}: {kb} KiB used, {stored} bytes charged (ratio {:.3})",
            (kb * 1024) as f64 / stored as f64
        );
    }
}

/// The limits are tight: one step past the largest accepted flat design is
/// refused, and the largest accepted one really is accepted (`Ok` means
/// `flatten()` was run and succeeded).
#[test]
fn the_byte_limits_are_sharp_for_flat_designs() {
    let (ok, _, _) = shape_with(&["mux_flat_max", "70031"]);
    assert_eq!(ok, "ok");
    let (no, secs, kb) = shape_with(&["mux_flat_max", "70032"]);
    assert!(no.contains("flattening_would_need_more_than"), "{no}");
    assert!(secs <= MAX_SECS && kb <= MAX_KB);
    // with every limit at its ceiling the storage ledger is what stops a
    // flat chain of 4-pin cells: 75 935 are accepted, 75 936 refused
    let (ok, _, _) = shape_with(&["cells_raised", "75935"]);
    assert_eq!(ok, "ok");
    let (no, _, _) = shape_with(&["cells_raised", "75936"]);
    assert!(no.contains("bytes_stored"), "{no}");
    // one instance takes 130 371 one-bit ports and not one more
    let (no, _, _) = shape_with(&["ports_max_instance", "130372"]);
    assert!(no.contains("bytes_stored"), "{no}");
}

/// Not defaults: a caller who raises every limit to its hard ceiling gets
/// larger netlists and pays for them, but still inside the bar.  The README
/// quotes these figures; this test pins them.
#[test]
fn raised_to_ceiling_shapes_stay_under_the_bar() {
    for s in ["wires_raised", "cells_raised", "raised_both_ledgers"] {
        let (verdict, secs, kb) = shape(s);
        assert_eq!(verdict, "ok", "{s}");
        assert!(secs <= RAISED_SECS, "{s}: {secs}s");
        assert!(kb <= RAISED_KB, "{s}: {kb} KiB exceeds the bar");
    }
}

/// The list in the example and the lists here must not drift apart: every
/// shape the example knows is asserted by some test above.
#[test]
fn every_shape_is_covered() {
    let out = Command::new(example())
        .arg("list")
        .output()
        .expect("run bricks_mem_worst_case example");
    let listed = String::from_utf8_lossy(&out.stdout).to_string();
    let here = [
        "wires_250k",
        "cells_100k",
        "regfile_512x32",
        "mux_flat_max",
        "ports_61x4096",
        "modules_4096",
        "ports_99k_instance",
        "ports_max_instance",
        "long_names",
        "deep_chain_63",
        "unused_plus_amplified",
        "name_clash_amplified",
        "long_prefix_amplified",
        "work_max",
        "builder_ids_1m",
        "combined_worst",
        "fill_one_port",
        "fill_long_ports",
        "fill_long_names",
        "fill_tiny_modules",
        "fill_const_same",
        "review3_combined",
        "review3_combined_raised",
        "combined_worst_raised",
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
