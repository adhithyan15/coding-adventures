//! Full-size versions of the reviewers' proofs of concept, release builds
//! only (a debug build is 10-50x slower).  Every shape runs in its own
//! process (`examples/bricks_mem_worst_case`) so that its `VmHWM`
//! high-water mark and its counts belong to it alone, and must stay within
//! the envelope below, whether the builder accepts or refuses it:
//!
//! * **memory**: the process high-water mark, against the 256 MB bar;
//! * **work**, counted, not timed: the builder's flat-work and storage
//!   ledgers, and every allocation the process makes, against a budget per
//!   shape (see [`BUDGETS`]).  The counts are the same on every run and
//!   every machine.
//!
//! The seconds are printed, as information.  They used to be asserted
//! (2 s per shape) and failed 6 of 13 scheduled main runs with the code
//! unchanged, every time while `hnl-aig`'s 1.6 GB ceiling test ran beside
//! this one in the same CI shard (issue #22497): a stopwatch on a shared
//! runner measures the runner (ING01 section 1, item 6).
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

/// Memory ceiling per shape with the DEFAULT limits, KiB: 230 MiB.  The bar
/// is 256 MB; the defaults are calibrated so that the worst case found
/// (`combined_worst`: both ledgers full at once, measured 209 MiB) leaves
/// headroom under it, and this threshold is what keeps it that way.
const MAX_KB: u64 = 230 * 1024;
/// Ceiling for the shapes that raise every limit to its hard ceiling: the
/// bar itself, 256 MiB (measured: 223 MiB at most, `combined_worst_raised`).
const RAISED_KB: u64 = 256 * 1024;

/// Every shape's work, as measured on 2026-12-22 (Rust 1.97, release):
/// `(shape, work, stored, allocs, alloc_bytes)`.
///
/// * `work` and `stored` are the builder's own ledgers when the shape
///   called `finish()`: the flat-work units `flatten()` is charged for and
///   the storage ledger's peak.  They come from the repository's cost
///   model, not from the toolchain, so they get a small margin
///   ([`LEDGER_MARGIN_PERCENT`]) that only lets a deliberate model tweak
///   through.
/// * `allocs` and `alloc_bytes` count what the whole process really did:
///   allocation calls and bytes requested, through the builder,
///   `validate()` and `flatten()`.  The standard library's collections
///   decide some of them, so they get a wider margin
///   ([`ALLOC_MARGIN_PERCENT`]) for a newer toolchain (CI installs the
///   current stable).
///
/// Three runs of every shape printed identical counts; nothing in them
/// depends on the clock, the load or a hash seed.  What they catch: a
/// design or cost-model change that makes a shape bigger (the ledgers),
/// and an implementation that does more work for the same design, such as
/// copying per comparison, rebuilding per item or flattening twice (the
/// allocation counts, see `wasted_work_is_caught_by_the_budget`).  What
/// they do not: a loop that gets slower without allocating, for instance
/// a linear search where a hash lookup was.  The README's `secs` column,
/// printed by every run, is where that would show.
const BUDGETS: &[(&str, u64, u64, u64, u64)] = &[
    ("wires_250k", 0, 83_665_408, 2_241_409, 229_805_371),
    ("cells_100k", 499_955, 114_493_081, 5_099_934, 363_413_181),
    (
        "regfile_512x32",
        609_069,
        111_990_901,
        5_199_660,
        400_700_739,
    ),
    ("mux_flat_max", 630_284, 116_045_898, 5_392_833, 407_573_048),
    ("ports_61x4096", 0, 6_030_282, 1_099, 18_191_211),
    ("modules_4096", 0, 23_244_628, 431_489, 23_655_623),
    (
        "ports_99k_instance",
        297_001,
        84_218_208,
        1_980_557,
        187_260_675,
    ),
    (
        "ports_max_instance",
        391_114,
        117_440_190,
        2_607_983,
        286_237_595,
    ),
    ("long_names", 0, 5_771_408, 70_380, 14_873_916),
    ("deep_chain_63", 451, 364_272, 8_857, 517_078),
    (
        "unused_plus_amplified",
        701_675,
        114_366_296,
        5_287_412,
        374_791_006,
    ),
    (
        "name_clash_amplified",
        696_150,
        114_525_461,
        5_534_143,
        379_739_435,
    ),
    (
        "long_prefix_amplified",
        30_360,
        580_445,
        111_064,
        163_678_267,
    ),
    ("work_max", 4_916_400, 39_901_252, 34_598, 208_206_047),
    ("builder_ids_1m", 0, 0, 1_000_014, 8_007_224),
    (
        "combined_worst",
        88_140,
        117_439_846,
        3_064_475,
        563_806_968,
    ),
    ("fill_one_port", 5, 117_378_689, 2_649_981, 213_168_346),
    ("fill_long_ports", 5, 117_381_175, 2_687_835, 283_391_637),
    ("fill_long_names", 5, 117_378_124, 1_497_728, 217_064_839),
    ("fill_tiny_modules", 5, 60_251_151, 1_121_626, 80_900_337),
    ("fill_const_same", 5, 117_378_729, 2_428_740, 229_097_528),
    ("fanout_outputs", 252_340, 117_439_417, 601_975, 19_287_763),
    ("empty_instances", 100_000, 43_802_962, 400_062, 23_209_837),
    ("gather_instances", 565_286, 114_719_596, 29_435, 2_977_230),
    (
        "wide_instance_outputs",
        983_162,
        15_797_344,
        200_904,
        10_888_901,
    ),
    ("hier_doubling", 0, 154_258, 1_819, 79_814),
    ("total_bits", 0, 96_487_328, 9_412, 64_471_759),
    ("pins_mem_100", 1_243_431, 117_426_994, 115_602, 8_620_516),
    ("pins_mem_4096", 1_019_987, 116_244_906, 43_771, 11_612_411),
    ("output_pins_mem", 340_431, 117_439_984, 788_634, 68_249_816),
    ("multi_cells", 0, 117_440_488, 1_641_189, 109_957_998),
    ("multi_empty_inst", 0, 117_440_096, 1_608_889, 109_693_860),
    ("multi_wires", 0, 117_440_256, 699_213, 47_829_356),
    ("deep_chain_100", 0, 367_738, 4_339, 196_913),
    ("bits_amp", 490_001, 82_323_048, 490_204, 32_735_274),
    ("and4_100k", 730_257, 117_439_201, 464_801, 41_879_645),
    ("long_name_wires", 0, 117_440_256, 341_476, 42_017_903),
    ("work_amp", 4_998_340, 40_562_932, 6_498, 20_324_980),
    ("mods_4097", 0, 5_767_168, 42_232, 2_645_596),
    ("review3_combined", 0, 117_439_755, 1_856_232, 104_885_323),
    (
        "review3_combined_raised",
        0,
        125_828_403,
        1_988_808,
        110_106_172,
    ),
    ("wires_raised", 0, 125_829_040, 3_370_826, 291_809_231),
    ("cells_raised", 683_420, 125_828_826, 5_847_441, 431_218_568),
    (
        "raised_both_ledgers",
        718_250,
        124_690_901,
        5_578_960,
        398_201_707,
    ),
    (
        "combined_worst_raised",
        94_016,
        125_825_900,
        3_281_506,
        601_868_638,
    ),
];

/// Margin on the two ledgers, in percent of the measured value.
const LEDGER_MARGIN_PERCENT: u64 = 2;
/// Margin on the allocation counts, in percent of the measured value.
const ALLOC_MARGIN_PERCENT: u64 = 10;

/// `measured` plus `percent` percent, rounded down.
fn with_margin(measured: u64, percent: u64) -> u64 {
    measured + measured * percent / 100
}

/// Does `run` stay inside the budget measured for `budget_of`?  `Err`
/// names every count that is over, and by how much.
fn within_budget(budget_of: &str, run: &Run) -> Result<(), String> {
    let &(_, work, stored, allocs, alloc_bytes) = BUDGETS
        .iter()
        .find(|b| b.0 == budget_of)
        .unwrap_or_else(|| panic!("no budget for {budget_of}"));
    let mut over = Vec::new();
    for (what, got, measured, percent) in [
        ("work", run.work, work, LEDGER_MARGIN_PERCENT),
        ("stored", run.stored, stored, LEDGER_MARGIN_PERCENT),
        ("allocs", run.allocs, allocs, ALLOC_MARGIN_PERCENT),
        (
            "alloc_bytes",
            run.alloc_bytes,
            alloc_bytes,
            ALLOC_MARGIN_PERCENT,
        ),
    ] {
        let max = with_margin(measured, percent);
        if got > max {
            over.push(format!(
                "{what} {got} > {max} ({:.2}x the measured {measured})",
                got as f64 / measured.max(1) as f64
            ));
        }
    }
    if over.is_empty() {
        Ok(())
    } else {
        Err(format!("{}: {}", run.shape, over.join("; ")))
    }
}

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

/// Shapes run one at a time, so that the suite itself needs the memory of
/// one shape, not of eight (the counts do not depend on it).
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One line of the example's output.
struct Run {
    shape: String,
    verdict: String,
    /// Information only: never asserted (see the file's documentation).
    secs: f64,
    kb: u64,
    work: u64,
    stored: u64,
    allocs: u64,
    alloc_bytes: u64,
}

fn shape_with(args: &[&str]) -> Run {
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
    let count = |key: &str| -> u64 {
        field(&line, key)
            .parse()
            .unwrap_or_else(|_| panic!("{key} in {line}"))
    };
    let run = Run {
        shape: args.join(" "),
        verdict: field(&line, "verdict=").to_string(),
        secs: field(&line, "secs=").parse().expect("secs"),
        kb: count("hwm_kb="),
        work: count("work="),
        stored: count("stored="),
        allocs: count("allocs="),
        alloc_bytes: count("alloc_bytes="),
    };
    println!(
        "{}: {} KiB, work {}, stored {}, {} allocations of {} bytes ({:.3} s, information only)",
        run.shape, run.kb, run.work, run.stored, run.allocs, run.alloc_bytes, run.secs
    );
    run
}

fn shape(name: &str) -> Run {
    shape_with(&[name])
}

/// `why` is `"ok"` or a fragment of the refusal message: the typed error is
/// part of the contract, not just "some error".
fn check(name: &str, why: &str) -> Run {
    let run = shape(name);
    let verdict = &run.verdict;
    if why == "ok" {
        assert_eq!(verdict, "ok", "{name}");
    } else {
        assert!(
            verdict.starts_with("refused:") && verdict.contains(why),
            "{name}: expected a refusal mentioning {why:?}, got {verdict}"
        );
    }
    assert!(
        run.kb <= MAX_KB,
        "{name}: {} KiB exceeds {MAX_KB} KiB",
        run.kb
    );
    within_budget(name, &run).unwrap();
    run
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
    let v = shape_with(&["combined_worst", "33522", "195"]).verdict;
    assert!(v.contains("bytes_stored"), "{v}");
    let v = shape_with(&["combined_worst", "32521", "196"]).verdict;
    assert!(v.contains("flattening_would_need_more_than"), "{v}");
    // every limit at its ceiling: 35 917 and 208
    let run = shape("combined_worst_raised");
    assert_eq!(run.verdict, "ok");
    assert!(run.kb <= RAISED_KB, "{} KiB", run.kb);
    within_budget("combined_worst_raised", &run).unwrap();
    let v = shape_with(&["combined_worst_raised", "35918", "208"]).verdict;
    assert!(v.contains("bytes_stored"), "{v}");
    let v = shape_with(&["combined_worst_raised", "34917", "209"]).verdict;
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
        let Run { kb, stored, .. } = check(s, why);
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
    assert_eq!(shape_with(&["mux_flat_max", "70031"]).verdict, "ok");
    let no = shape_with(&["mux_flat_max", "70032"]);
    assert!(
        no.verdict.contains("flattening_would_need_more_than"),
        "{}",
        no.verdict
    );
    // one cell more than `mux_flat_max`, refused: inside its envelope
    assert!(no.kb <= MAX_KB, "{} KiB", no.kb);
    within_budget("mux_flat_max", &no).unwrap();
    // with every limit at its ceiling the storage ledger is what stops a
    // flat chain of 4-pin cells: 75 935 are accepted, 75 936 refused
    assert_eq!(shape_with(&["cells_raised", "75935"]).verdict, "ok");
    let no = shape_with(&["cells_raised", "75936"]).verdict;
    assert!(no.contains("bytes_stored"), "{no}");
    // one instance takes 130 371 one-bit ports and not one more
    let no = shape_with(&["ports_max_instance", "130372"]).verdict;
    assert!(no.contains("bytes_stored"), "{no}");
}

/// Not defaults: a caller who raises every limit to its hard ceiling gets
/// larger netlists and pays for them, but still inside the bar.  The README
/// quotes these figures; this test pins them.
#[test]
fn raised_to_ceiling_shapes_stay_under_the_bar() {
    for s in ["wires_raised", "cells_raised", "raised_both_ledgers"] {
        let run = shape(s);
        assert_eq!(run.verdict, "ok", "{s}");
        assert!(run.kb <= RAISED_KB, "{s}: {} KiB exceeds the bar", run.kb);
        within_budget(s, &run).unwrap();
    }
}

/// Negative controls: the budget is not decoration.  Each run below does
/// more work than the shape whose budget it is held to, and must be caught.
///
/// * `waste_regfile_built_twice` builds the `regfile_512x32` design, throws
///   it away and builds it again: the same verdict and the same ledgers,
///   twice the allocations.  Only the allocation counts can see this kind
///   of waste.
/// * `wires_raised` and `cells_raised` are `wires_250k` and `cells_100k`
///   grown to the raised limits (1.5 and about 0.76 times as many items,
///   the latter of the more expensive `MUX2`): the ledgers see these.
#[test]
fn wasted_work_is_caught_by_the_budget() {
    let twice = shape("waste_regfile_built_twice");
    assert_eq!(twice.verdict, "ok");
    let base = shape("regfile_512x32");
    assert_eq!(
        (twice.work, twice.stored),
        (base.work, base.stored),
        "the same design, so the same ledgers"
    );
    let why = within_budget("regfile_512x32", &twice).unwrap_err();
    println!("{why}");
    assert!(
        why.contains("allocs") && why.contains("alloc_bytes"),
        "{why}"
    );
    assert!(!why.contains("work ") && !why.contains("stored "), "{why}");
    assert!(
        twice.allocs >= 19 * base.allocs / 10,
        "about twice the allocations: {} vs {}",
        twice.allocs,
        base.allocs
    );

    let why = within_budget("wires_250k", &shape("wires_raised")).unwrap_err();
    println!("{why}");
    assert!(why.contains("stored") && why.contains("allocs"), "{why}");
    let why = within_budget("cells_100k", &shape("cells_raised")).unwrap_err();
    println!("{why}");
    assert!(why.contains("work") && why.contains("stored"), "{why}");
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
    let mut budgeted: Vec<&str> = BUDGETS.iter().map(|b| b.0).collect();
    listed.sort_unstable();
    here.sort_unstable();
    budgeted.sort_unstable();
    assert_eq!(listed, here);
    // ... and every shape has a work budget
    assert_eq!(listed, budgeted);
}
