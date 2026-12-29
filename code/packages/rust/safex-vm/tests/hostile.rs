//! # The hostile suite (MH1): attack the engine on purpose
//!
//! Fuzzing finds what random mutation stumbles on. These cases are built to
//! hurt: absurdly deep trees, products that overflow, checker worst cases,
//! quadratic inputs, templates with a million parts. **Every case must end in
//! a typed error or a correct result**, and every case is run under four
//! watches:
//!
//! | Watch | How |
//! |---|---|
//! | memory | this binary's own counting allocator; peak ≤ a stated bound |
//! | stack | each case runs on a 64 KiB thread, so recursion over input depth would abort |
//! | steps | the meters, checked against the modelled bound where one applies |
//! | time | a generous wall-clock ceiling |
//! | pace | wall time against the work the meters charged |
//!
//! The **pace** watch is for work the meters do not see: a matching call may
//! take `PACE_FLOOR` plus `NANOS_PER_UNIT` for each unit (step or decoded
//! scalar) it is known to have charged, and no longer (times `PACE_FACTOR`
//! when built without optimisation). It covers the matching calls this file
//! makes through its `is_match`, `find`, `find_all`, `split`, `replace` and
//! `marked` helpers. **Not paced**: `compile`; the direct calls of the sweep
//! over every budget at zero, one and the maximum; the all-maximum `replace`
//! there; and the calls `forgetful()` makes to size the workspace.
//!
//! The memory bounds are made of the configured budgets plus the constants
//! below. A budget says what one part may keep; the constants cover the
//! tables that are linear in the pattern (and so bounded by the node and
//! instruction budgets rather than by a byte budget).
//!
//! Each case prints one row: `HOSTILE | name | outcome | peak | time`.
//! Run with `--nocapture` to see them.

#[allow(dead_code)] // the hostile suite uses the matcher, not the conflict search
#[path = "support/oracle.rs"]
mod oracle;

use oracle::{all_matches, Policy};
use safex_vm::generate::{
    compare, GenerateError, GenerateResource, GenerationLimits, Generator, Rng, Work,
};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, LazyRepetition, LineFamily, MatchPolicy, NotInM1, PositionKind,
    ValueModifier,
};
use safex_vm::{
    modelled_iteration_step_bound, modelled_step_bound, AmbiguityAnalysis, CheckedPattern,
    CompileError, Extent, Ir, LeadSet, Limits, Match, MatchError, MatchResource, NodeId, NodeKind,
    Operation, Pattern, SafeScan, Scanned, StartScan, TemplatePart, Usage,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// --- The counting allocator --------------------------------------------------
//
// This test binary is an application of its own, so it may choose its
// allocator. The counts are per thread: each case runs on its own thread, so
// tests running beside it do not disturb the measurement.

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    /// Every byte ever handed out: a copy that is freed at once leaves no
    /// trace in the peak, only here.
    static TOTAL: Cell<usize> = const { Cell::new(0) };
}

fn record(grow: isize, transient: isize) {
    let new = transient.max(grow).max(0) as usize;
    let _ = TOTAL.try_with(|total| total.set(total.get().saturating_add(new)));
    // `try_with`: a thread that is being torn down may still allocate.
    let _ = LIVE.try_with(|live| {
        let high = live.get() + transient;
        live.set(live.get() + grow);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(high).max(live.get())));
    });
}

struct Counting;

#[allow(unsafe_code)]
// SAFETY: every call is forwarded unchanged to the system allocator, which
// upholds the contract; the bookkeeping does not allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            record(layout.size() as isize, 0);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        System.dealloc(p, layout);
        record(-(layout.size() as isize), 0);
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let q = System.realloc(p, layout, size);
        if !q.is_null() {
            // Old and new may both be live while the data moves.
            record(size as isize - layout.size() as isize, size as isize);
        }
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// --- The harness -------------------------------------------------------------

const KIB: usize = 1024;
const MIB: usize = 1024 * 1024;
/// Fixed overhead of a case: small vectors, error values, thread startup.
const BASE: usize = 64 * KIB;
/// Tables the validator, lowering and checker keep per IR node.
const NODE_BYTES: usize = 256;
/// Instructions, layout and checker scratch, per instruction.
const INST_BYTES: usize = 256;
/// One lowering task, per compile step.
const TASK_BYTES: usize = 96;
/// The wall-clock ceiling. Generous on purpose: this catches hangs.
const CEILING: Duration = Duration::from_secs(60);
const STACK: usize = 64 * KIB;
/// The ceiling for the long-stop case, far above what it takes when the work
/// per position does not depend on the stop's length.
const LONG_STOP_CEILING: Duration = Duration::from_secs(8);

/// Run `f` on a small stack, measuring its peak allocation and time.
fn case<T: Send>(name: &str, bound: usize, f: impl FnOnce() -> (String, T) + Send) -> T {
    let (outcome, value, peak, time) = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(scope, || {
                LIVE.with(|l| l.set(0));
                PEAK.with(|p| p.set(0));
                let started = Instant::now();
                let (outcome, value) = f();
                let time = started.elapsed();
                (outcome, value, PEAK.with(Cell::get).max(0) as usize, time)
            })
            .expect("a thread")
            .join()
            .unwrap_or_else(|_| panic!("{name}: panicked"))
    });
    println!(
        "HOSTILE | {name} | {outcome} | {} KiB (bound {} KiB) | {} ms",
        peak.div_ceil(KIB),
        bound / KIB,
        time.as_millis()
    );
    assert!(peak <= bound, "{name}: peak {peak} over the bound {bound}");
    assert!(time <= CEILING, "{name}: took {time:?}");
    value
}

/// The most a compile may allocate under `limits` for a tree of `nodes`.
fn compile_bound(limits: &Limits, nodes: usize, instructions: usize) -> usize {
    let tasks = (limits.max_compile_steps as usize).min(4 * instructions + 4 * nodes + 200_000);
    BASE + NODE_BYTES * nodes
        + INST_BYTES * instructions
        + TASK_BYTES * tasks
        + limits.max_ambiguity_check_bytes as usize
}

/// The most a match operation may allocate: its workspace, and its results
/// and output (a growing vector briefly holds up to three times its length).
fn run_bound(limits: &Limits) -> usize {
    BASE + limits.max_vm_workspace_bytes as usize
        + 3 * limits.max_result_bytes
        + 3 * limits.max_output_bytes
}

fn show_compile(result: &Result<CheckedPattern, CompileError>) -> String {
    match result {
        Ok(p) => match p.ambiguity_analysis() {
            AmbiguityAnalysis::Unambiguous => "ok".into(),
            AmbiguityAnalysis::NotAnalysed => "ok, ambiguity not analysed".into(),
            AmbiguityAnalysis::NotApplicable => "ok, leftmost-first".into(),
            AmbiguityAnalysis::Ambiguous(a) => format!("ok, reports {}", a.id.as_str()),
        },
        Err(e) => format!("{} ({})", e.id.as_str(), e.explanation),
    }
}

fn show<T>(result: &Result<T, MatchError>) -> String {
    match result {
        Ok(_) => "ok".into(),
        Err(MatchError::LimitExceeded { resource, .. }) => format!("{resource:?} limit"),
        Err(e) => format!("{e:?}"),
    }
}

// --- Pace: work done against work charged -------------------------------------
//
// A meter is only a bound on time if every metered unit buys a bounded amount
// of real work. A loop that does `O(program)` work per position and charges
// `O(1)` for it passes every step-count assertion and still takes seconds (the
// M1 review finding: each position rescanned a 131 000-state automaton, about
// 3 900 ns per unit).

/// Real time one charged unit may stand for.
///
/// Calibrated on 22 December 2026 (macOS, arm64, this suite's opt-level 2
/// with debug assertions, four test threads): healthy calls long enough to
/// measure ran at 6 to 90 ns a unit, the slowest a search stopped by
/// `max_decode_steps`, so this is over five times the worst. The defect ran at
/// 3 000 ns a unit, six times over it.
const NANOS_PER_UNIT: u64 = 500;
/// Time a call may take whatever it charged: workspace setup, output copied by
/// the byte, a descheduled thread, a slow or loaded machine. The slowest
/// healthy call with next to no units (4096 copies of 1 MiB refused) took
/// about 0.4 s. The defect took 15.7 s where 4.6 s were allowed.
///
/// The floor is also the watch's blind spot: unmetered work that stays under
/// it is not seen.
const PACE_FLOOR: Duration = Duration::from_secs(2);

/// What the whole allowance is multiplied by when this crate is built without
/// optimisation (`build.rs` reads `OPT_LEVEL`). Measured on the same machine
/// on 22 December 2026, the calls that take long enough to time ran 10 to 14
/// times slower at opt-level 0 than at 2, and the worst of them needed 3.1
/// times the opt-level 2 allowance; 8 leaves that one a margin of over two.
/// The BUILD profile is opt-level 2, so its allowance is unchanged.
const UNOPTIMISED_FACTOR: u32 = 8;

const PACE_FACTOR: u32 = if cfg!(safex_unoptimised) {
    UNOPTIMISED_FACTOR
} else {
    1
};

/// Steps plus decoded scalars.
fn spent(usage: Usage) -> u64 {
    usage.steps.saturating_add(usage.decode_steps)
}

/// What a call that ended in `error` is known to have charged: the budget it
/// ran out of, or one unit for each of the matches it found. Nothing
/// otherwise, which holds the call to the floor alone.
fn spent_before(error: &MatchError) -> u64 {
    use MatchResource::{DecodeSteps, IterationSteps, MatchSteps, Matches};
    match *error {
        MatchError::LimitExceeded {
            resource: MatchSteps | IterationSteps | DecodeSteps | Matches,
            limit,
        } => limit,
        _ => 0,
    }
}

fn pace(name: &str, time: Duration, units: u64) {
    let allowed =
        (PACE_FLOOR + Duration::from_nanos(units.saturating_mul(NANOS_PER_UNIT))) * PACE_FACTOR;
    println!(
        "PACE | {name} | {units} units | {} ns/unit | {} ms of {} ms",
        time.as_nanos() / u128::from(units.max(1)),
        time.as_millis(),
        allowed.as_millis()
    );
    assert!(
        time <= allowed,
        "{name}: {time:?} for {units} metered units, allowed {allowed:?}: unmetered work?"
    );
}

/// Run one matching call under all the watches. `units` says what a successful
/// call charged.
fn operate<T: Send>(
    name: &str,
    bound: usize,
    units: impl FnOnce(&T) -> u64,
    call: impl FnOnce() -> Result<T, MatchError> + Send,
) -> Result<T, MatchError> {
    let (result, time) = case(name, bound, || {
        let started = Instant::now();
        let result = call();
        let time = started.elapsed();
        (show(&result), (result, time))
    });
    let charged = match &result {
        Ok(value) => units(value),
        Err(e) => spent_before(e),
    };
    pace(name, time, charged);
    result
}

fn is_match(
    name: &str,
    bound: usize,
    checked: &CheckedPattern,
    text: &str,
) -> Result<bool, MatchError> {
    operate(
        name,
        bound,
        |&(_, usage)| spent(usage),
        || checked.is_match_with_usage(text),
    )
    .map(|(answer, _)| answer)
}

fn find(
    name: &str,
    bound: usize,
    checked: &CheckedPattern,
    text: &str,
) -> Result<(Option<Match>, Usage), MatchError> {
    operate(
        name,
        bound,
        |&(_, usage)| spent(usage),
        || checked.find_with_usage(text),
    )
}

fn find_all(
    name: &str,
    bound: usize,
    checked: &CheckedPattern,
    text: &str,
) -> Result<(Vec<Match>, Usage), MatchError> {
    operate(
        name,
        bound,
        |(_, usage)| spent(*usage),
        || checked.find_all_with_usage(text),
    )
}

/// What `find_all` charges on `text`, run again for the calls that do not
/// report usage (`split`, `replace`). They make the same searches, so a
/// successful one charged no less; zero if it cannot be had.
fn searches(checked: &CheckedPattern, text: &str) -> u64 {
    checked
        .find_all_with_usage(text)
        .map_or(0, |(_, usage)| spent(usage))
}

/// [`operate`] for `split` and `replace`. Running out of `max_output_bytes`
/// says nothing about the units charged, although the searches up to that
/// point were real work, so that error is counted like a success: by what
/// `find_all` charges on the same text. That is at most the whole of the
/// searching, never more.
fn rewrite<T: Send>(
    name: &str,
    bound: usize,
    checked: &CheckedPattern,
    text: &str,
    call: impl FnOnce() -> Result<T, MatchError> + Send,
) -> Result<T, MatchError> {
    let (result, time) = case(name, bound, || {
        let started = Instant::now();
        let result = call();
        let time = started.elapsed();
        (show(&result), (result, time))
    });
    let charged = match &result {
        Ok(_)
        | Err(MatchError::LimitExceeded {
            resource: MatchResource::OutputBytes,
            ..
        }) => searches(checked, text),
        Err(e) => spent_before(e),
    };
    pace(name, time, charged);
    result
}

fn split<'t>(
    name: &str,
    bound: usize,
    checked: &CheckedPattern,
    text: &'t str,
) -> Result<Vec<&'t str>, MatchError> {
    rewrite(name, bound, checked, text, || checked.split(text))
}

fn replace(
    name: &str,
    bound: usize,
    checked: &CheckedPattern,
    text: &str,
    template: &[TemplatePart],
) -> Result<String, MatchError> {
    rewrite(name, bound, checked, text, || {
        checked.replace(text, template)
    })
}

/// Compile under watch.
fn compiled(name: &str, pattern: &Pattern, limits: Limits) -> Result<CheckedPattern, CompileError> {
    let nodes = pattern.nodes.len();
    let instructions = (limits.max_instructions as usize).min(1 << 20);
    let bound = compile_bound(&limits, nodes, instructions);
    case(&format!("compile {name}"), bound, || {
        let result = CheckedPattern::compile(pattern, limits);
        (show_compile(&result), result)
    })
}

fn refused(name: &str, pattern: &Pattern, limits: Limits, id: &str) {
    let e = compiled(name, pattern, limits).expect_err(name);
    assert_eq!(e.id.as_str(), id, "{name}: {e}");
}

fn accepted(name: &str, pattern: &Pattern, limits: Limits) -> CheckedPattern {
    compiled(name, pattern, limits).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn resource<T: std::fmt::Debug>(result: Result<T, MatchError>) -> String {
    match result {
        Err(MatchError::LimitExceeded { resource, .. }) => format!("{resource:?}"),
        other => panic!("expected a limit error, got {other:?}"),
    }
}

fn pattern(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    ir.finish(root, extent)
}

fn reporting(mut p: Pattern) -> Pattern {
    p.policies.ambiguity = AmbiguityPolicy::Report;
    p
}

fn anything(ir: &mut Ir) -> NodeId {
    ir.add(NodeKind::Set {
        ranges: vec![(0, 0xD7FF), (0xE000, 0x10_FFFF)],
    })
}

// --- Trees -------------------------------------------------------------------

const DEEP: usize = 1_000_000;

/// One way to wrap a node in another.
type Wrap = fn(&mut Ir, NodeId) -> NodeId;
/// A named shape that depends on the line family.
type LineShape = fn(&mut Ir, LineFamily) -> NodeId;

/// Budgets opened wide enough for a million-node tree; the instruction,
/// program, checker and run budgets stay at their defaults.
fn wide() -> Limits {
    Limits {
        max_ast_nodes: 4_000_000,
        max_nesting_depth: 4_000_000,
        max_compile_steps: 16_000_000,
        ..Limits::default()
    }
}

fn chain(f: impl Fn(&mut Ir, NodeId) -> NodeId) -> Pattern {
    pattern(Extent::Search, |ir| {
        let mut node = ir.literal("a");
        for _ in 0..DEEP {
            node = f(ir, node);
        }
        node
    })
}

#[test]
fn trees_a_million_deep() {
    let base = Limits::default();
    // Shapes that lower to a tiny program: they must compile and run.
    let flat: [(&str, Wrap); 3] = [
        ("seq chain 10^6", |ir, n| ir.seq(&[n])),
        ("one-branch choice chain 10^6", |ir, n| ir.choice(&[n])),
        ("repeat{1,1} chain 10^6", |ir, n| ir.repeat(n, 1, Some(1))),
    ];
    for (name, f) in flat {
        let p = chain(f);
        refused(&format!("{name}, default budgets"), &p, base, "SFX-LIM-002");
        refused(
            &format!("{name}, depth budget only"),
            &p,
            Limits {
                max_ast_nodes: 4_000_000,
                ..base
            },
            "SFX-LIM-002",
        );
        let checked = accepted(name, &p, wide());
        let found = find("find on it", run_bound(&base), &checked, "xxaxx").map(|(found, _)| found);
        assert_eq!(found.unwrap().unwrap().span, 2..3);
    }
    // Shapes whose program grows with depth: refused before anything is built.
    let growing: [(&str, Wrap); 4] = [
        ("optional chain 10^6", |ir, n| ir.repeat(n, 0, Some(1))),
        ("star chain 10^6", |ir, n| ir.repeat(n, 0, None)),
        ("plus chain 10^6", |ir, n| ir.repeat(n, 1, None)),
        ("two-branch choice chain 10^6", |ir, n| {
            let b = ir.literal("b");
            ir.choice(&[n, b])
        }),
    ];
    for (name, f) in growing {
        let p = chain(f);
        refused(name, &p, wide(), "SFX-LIM-004");
    }
    // A capture at every level: names are data the caller already holds.
    let mut names = 0_usize;
    let mut ir = Ir::new();
    let mut node = ir.literal("a");
    for _ in 0..DEEP {
        names += 1;
        node = ir.capture(&format!("c{names}"), node);
    }
    let p = ir.finish(node, Extent::Search);
    refused("capture chain 10^6", &p, base, "SFX-LIM-002");
    refused(
        "capture chain 10^6, wide",
        &p,
        Limits {
            max_name_bytes: 64 * MIB,
            ..wide()
        },
        "SFX-LIM-004",
    );
}

#[test]
fn a_hundred_thousand_branches() {
    let n = 100_000;
    let p = pattern(Extent::Search, |ir| {
        let branches: Vec<NodeId> = (0..n).map(|_| ir.literal("a")).collect();
        ir.choice(&branches)
    });
    let base = Limits::default();
    refused("10^5 branches, default budgets", &p, base, "SFX-LIM-002");
    let nodes = Limits {
        max_ast_nodes: 200_000,
        ..base
    };
    refused(
        "10^5 branches, node budget raised",
        &p,
        nodes,
        "SFX-LIM-004",
    );
    let limits = Limits {
        max_instructions: 1_000_000,
        max_compile_steps: 4_000_000,
        max_program_bytes: 64 << 20,
        ..nodes
    };
    refused(
        "10^5 branches, all but checker raised",
        &p,
        limits,
        "SFX-LIM-007",
    );
    let checked = accepted("10^5 branches, ambiguity: report", &reporting(p), limits);
    let found = find(
        "find on 10^5 branches",
        run_bound(&limits),
        &checked,
        "zzza",
    )
    .map(|(found, _)| found);
    assert_eq!(found.unwrap().unwrap().span, 3..4);
    // The thread budget bites when a call runs; a workspace too small for any
    // call is refused at compile time.
    let branches = |limits: Limits, name: &str| {
        let mut ir = Ir::new();
        // Sets, not literals: equal literals would share one trie path, and
        // so one thread.
        let branches: Vec<NodeId> = (0..n).map(|_| ir.set(&[('a', 'a')])).collect();
        let root = ir.choice(&branches);
        let p = reporting(ir.finish(root, Extent::Search));
        let limits = Limits {
            max_class_ranges: n,
            ..limits
        };
        compiled(name, &p, limits)
    };
    let tight = Limits {
        max_live_threads: 100,
        ..limits
    };
    let checked = branches(tight, "10^5 branches, 100 threads").expect("compiles");
    assert_eq!(
        resource(
            find(
                "10^5 branches, 100 threads",
                run_bound(&tight),
                &checked,
                "a"
            )
            .map(|(found, _)| found)
        ),
        "LiveThreads"
    );
    let tight = Limits {
        max_vm_workspace_bytes: 1 << 20,
        ..limits
    };
    let refused = branches(tight, "10^5 branches, 1 MiB workspace").expect_err("no call could run");
    assert_eq!(refused.id.as_str(), "SFX-LIM-006");
}

/// `n` captured letters in a row.
fn captured_letters(extent: Extent, n: usize) -> Pattern {
    pattern(extent, |ir| {
        let steps: Vec<NodeId> = (0..n)
            .map(|i| {
                let a = ir.literal("a");
                ir.capture(&format!("c{i}"), a)
            })
            .collect();
        ir.seq(&steps)
    })
}

#[test]
fn ten_thousand_captures() {
    let base = Limits::default();
    // Anchored: one thread. (Searched anywhere, every start would carry its
    // own 160 KiB of slots; see `the_workspace_formula_covers_the_slots`.)
    let p = captured_letters(Extent::WholeText, 10_000);
    refused("10^4 captures, default budgets", &p, base, "SFX-LIM-002");
    let wide = Limits {
        max_ast_nodes: 100_000,
        max_name_bytes: MIB,
        ..base
    };
    refused("10^4 captures, names allowed", &p, wide, "SFX-LIM-004");
    let limits = Limits {
        max_capture_slots: 20_000,
        max_instructions: 100_000,
        ..wide
    };
    // The workspace formula prices a slot vector per thread: far too much,
    // for every call, so compiling says so.
    refused(
        "10^4 captures, default workspace",
        &p,
        limits,
        "SFX-LIM-006",
    );
    let text = "a".repeat(10_000);
    let open = Limits {
        max_vm_workspace_bytes: 1 << 40,
        ..limits
    };
    let checked = accepted("10^4 captures, workspace allowed", &p, open);
    // 20,000 saves weighing 20,001 each.
    assert_eq!(
        resource(find("find, default steps", 64 * MIB, &checked, &text).map(|(found, _)| found)),
        "MatchSteps"
    );
    let open = Limits {
        max_match_steps: u64::MAX,
        ..open
    };
    let checked = accepted("10^4 captures, steps allowed", &p, open);
    let found = find("find 10^4 captures", 64 * MIB, &checked, &text)
        .map(|(found, _)| found)
        .unwrap()
        .unwrap();
    assert_eq!(found.captures.len(), 10_000);
    assert_eq!(found.captures[9_999], Some(9_999..10_000));
}

/// Searched anywhere, a thread per start position each owns a copy of the
/// slots. The workspace the VM asked for must really cover them.
#[test]
fn the_workspace_formula_covers_the_slots() {
    let limits = Limits {
        max_capture_slots: 2_000,
        max_instructions: 10_000,
        max_vm_workspace_bytes: 1 << 30,
        max_match_steps: u64::MAX,
        max_name_bytes: MIB,
        ..Limits::default()
    };
    let p = captured_letters(Extent::Search, 1_000);
    let checked = accepted("1000 captures, searched", &p, limits);
    let text = "a".repeat(1_000);
    let (usage, peak) = case("1000 captures, 1000 threads", 64 * MIB, || {
        LIVE.with(|l| l.set(0));
        PEAK.with(|p| p.set(0));
        let started = Instant::now();
        let r = checked.find_with_usage(&text);
        let time = started.elapsed();
        let peak = PEAK.with(Cell::get) as u64;
        let usage = r.map(|(_, usage)| usage);
        pace(
            "1000 captures, 1000 threads",
            time,
            usage.as_ref().map_or_else(spent_before, |&u| spent(u)),
        );
        (show(&usage), (usage, peak))
    });
    let claimed = usage.expect("found").workspace_bytes;
    println!("HOSTILE | workspace | measured {peak} of {claimed} claimed");
    assert!(peak <= claimed + BASE as u64, "{peak} > {claimed}");
}

/// Thousands of capture tags with nothing between them: one reader saves them
/// all without consuming, the checker's worst case for memory.
fn empty_captures(n: usize) -> Pattern {
    pattern(Extent::Search, |ir| {
        let mut steps: Vec<NodeId> = (0..n)
            .map(|i| {
                let nothing = ir.seq(&[]);
                ir.capture(&format!("c{i}"), nothing)
            })
            .collect();
        steps.push(ir.literal("a"));
        ir.seq(&steps)
    })
}

#[test]
fn thousands_of_capture_tags_stay_within_the_checker_budgets() {
    let limits = Limits {
        max_ast_nodes: 100_000,
        max_name_bytes: MIB,
        max_capture_slots: 20_000,
        max_instructions: 100_000,
        // This is about the checker: let the VM's workspace check pass.
        max_vm_workspace_bytes: 1 << 40,
        ..Limits::default()
    };
    let p = empty_captures(10_000);
    refused("10^4 empty captures", &p, limits, "SFX-LIM-007");
    // With steps unlimited, the byte budget alone must stop it.
    let tight = Limits {
        max_ambiguity_check_steps: u64::MAX,
        max_ambiguity_check_bytes: MIB as u64,
        ..limits
    };
    refused(
        "10^4 empty captures, 1 MiB checker",
        &p,
        tight,
        "SFX-LIM-007",
    );
}

#[test]
fn names_of_a_megabyte() {
    let long = "n".repeat(MIB);
    let p = pattern(Extent::Search, |ir| {
        let a = ir.literal("a");
        ir.capture(&long, a)
    });
    let base = Limits::default();
    refused("1 MiB capture name, default", &p, base, "SFX-LIM-002");
    let limits = Limits {
        max_name_bytes: 2 * MIB,
        ..base
    };
    let checked = case("compile 1 MiB capture name", 4 * MIB, || {
        let r = CheckedPattern::compile(&p, limits);
        (show_compile(&r), r.expect("fits"))
    });
    let template = [TemplatePart::Capture(vec![long.clone()])];
    let out = replace(
        "replace by a 1 MiB name",
        run_bound(&base),
        &checked,
        "xax",
        &template,
    );
    assert_eq!(out.unwrap(), "xax");
    let unknown = [TemplatePart::Capture(vec!["m".repeat(MIB)])];
    assert_eq!(
        replace(
            "replace by an unknown 1 MiB name",
            BASE,
            &checked,
            "xax",
            &unknown
        ),
        Err(MatchError::UnknownCapture { part: 0 })
    );
    for (name, segments, id) in [
        (
            "10^6 empty segments",
            vec![String::new(); DEEP],
            "SFX-IR-001",
        ),
        ("10^6 segments", vec!["a".to_string(); DEEP], "SFX-LIM-002"),
        ("no segments", Vec::new(), "SFX-IR-001"),
        ("a dotted name", vec!["a.b".into()], "SFX-IR-001"),
        ("a non-ASCII name", vec!["\u{430}".into()], "SFX-IR-001"),
        ("a NUL in a name", vec!["a\0".into()], "SFX-IR-001"),
    ] {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let root = ir.add(NodeKind::Capture {
            name: segments,
            child: a,
            modifier: ValueModifier::Raw,
        });
        refused(name, &ir.finish(root, Extent::Search), base, id);
    }
}

fn set_pattern(ranges: Vec<(u32, u32)>) -> Pattern {
    pattern(Extent::Search, |ir| ir.add(NodeKind::Set { ranges }))
}

#[test]
fn sets_of_a_hundred_thousand_ranges() {
    let base = Limits::default();
    let canonical: Vec<(u32, u32)> = (0..100_000_u32)
        .map(|i| {
            // Every other scalar, stepping over the surrogates.
            let c = 2 * i;
            let c = if c >= 0xD800 { c + 0x800 } else { c };
            (c, c)
        })
        .collect();
    refused(
        "10^5 ranges, default",
        &set_pattern(canonical.clone()),
        base,
        "SFX-LIM-002",
    );
    let limits = Limits {
        max_class_ranges: 100_000,
        ..base
    };
    let checked = accepted("10^5 ranges", &set_pattern(canonical.clone()), limits);
    let text = "\u{1}".repeat(500) + "\u{2}";
    let found =
        find("find in 10^5 ranges", run_bound(&base), &checked, &text).map(|(found, _)| found);
    assert_eq!(found.unwrap().unwrap().span, 500..501);
    // Each character costs the whole table, and is charged so.
    let text = "\u{1}".repeat(10_000);
    assert_eq!(
        resource(
            find(
                "10^4 misses in 10^5 ranges",
                run_bound(&base),
                &checked,
                &text
            )
            .map(|(found, _)| found)
        ),
        "MatchSteps"
    );
    let mut reversed = canonical.clone();
    reversed.reverse();
    let mut overlapping = canonical.clone();
    overlapping[1] = overlapping[0];
    for (name, ranges) in [
        ("10^5 unsorted ranges", reversed),
        ("10^5 ranges, one repeated", overlapping),
        ("no ranges", vec![]),
        ("touching ranges", vec![(1, 2), (3, 4)]),
        ("overlapping ranges", vec![(1, 5), (3, 4)]),
        ("reversed bounds", vec![(5, 1)]),
        ("a surrogate", vec![(0xD800, 0xD800)]),
        ("across the surrogates", vec![(0, 0x10_FFFF)]),
        ("ending in a surrogate", vec![(0xD7FF, 0xD800)]),
        ("starting in a surrogate", vec![(0xDFFF, 0xE000)]),
        ("past U+10FFFF", vec![(0x11_0000, 0x11_0000)]),
        ("up to u32::MAX", vec![(0xE000, u32::MAX)]),
    ] {
        refused(name, &set_pattern(ranges), limits, "SFX-IR-001");
    }
    let edges = vec![(0xD7FF, 0xD7FF), (0xE000, 0xE000), (0x10_FFFF, 0x10_FFFF)];
    let checked = accepted("surrogate and top edges", &set_pattern(edges), base);
    let all = find_all(
        "find_all at the edges",
        run_bound(&base),
        &checked,
        "\u{D7FF}a\u{E000}\u{10FFFF}",
    )
    .map(|(found, _)| found);
    assert_eq!(all.unwrap().len(), 3);
}

fn repeated(bounds: &[(u32, Option<u32>)], child: &str) -> Pattern {
    pattern(Extent::Search, |ir| {
        let mut node = if child.is_empty() {
            ir.seq(&[])
        } else {
            ir.literal(child)
        };
        for &(min, max) in bounds {
            node = ir.repeat(node, min, max);
        }
        node
    })
}

#[test]
fn repetition_bounds_that_overflow() {
    let base = Limits::default();
    let max = u32::MAX;
    let thousand = (1000, Some(1000));
    for (name, p, id) in [
        (
            "min = u32::MAX",
            repeated(&[(max, None)], "a"),
            "SFX-LIM-003",
        ),
        (
            "max = u32::MAX",
            repeated(&[(0, Some(max))], "a"),
            "SFX-LIM-003",
        ),
        ("min > max", repeated(&[(2, Some(1))], "a"), "SFX-IR-001"),
        (
            "{1000}{1000}{1000}",
            repeated(&[thousand; 3], "a"),
            "SFX-LIM-004",
        ),
        (
            "{1000}{1000}{1000} of nothing",
            repeated(&[thousand; 3], ""),
            "SFX-LIM-004",
        ),
        (
            "{100000}{100000} of nothing",
            repeated(&[(100_000, Some(100_000)); 2], ""),
            "SFX-LIM-004",
        ),
    ] {
        refused(name, &p, base, id);
    }
    let open = Limits {
        max_repeat: max,
        ..base
    };
    for (name, p) in [
        ("{u32::MAX} raised", repeated(&[(max, Some(max))], "a")),
        ("{u32::MAX,} raised", repeated(&[(max, None)], "a")),
        ("{0,u32::MAX} raised", repeated(&[(0, Some(max))], "a")),
        ("{u32::MAX} of nothing", repeated(&[(max, Some(max))], "")),
        ("u32::MAX cubed", repeated(&[(max, Some(max)); 3], "a")),
    ] {
        refused(name, &p, open, "SFX-LIM-004");
    }
    // Saturating sizes with the compile budget also wide open: the
    // instruction and byte budgets still refuse.
    let wider = Limits {
        max_compile_steps: u64::MAX,
        ..open
    };
    let cubed = repeated(&[(max, Some(max)); 3], "a");
    refused(
        "u32::MAX cubed, compile steps open",
        &cubed,
        wider,
        "SFX-LIM-004",
    );
    let widest = Limits {
        max_instructions: u64::MAX,
        ..wider
    };
    refused(
        "u32::MAX cubed, instructions open",
        &cubed,
        widest,
        "SFX-LIM-004",
    );
    // A large but legal bound, of nothing.
    let checked = accepted(
        "{100000} of nothing",
        &repeated(&[(100_000, Some(100_000))], ""),
        base,
    );
    assert!(is_match("is_match of it", run_bound(&base), &checked, "x").unwrap());
}

#[test]
fn loops_that_consume_nothing() {
    let base = Limits::default();
    let line = LineFamily::Safex;
    let shapes: [(&str, LineShape); 6] = [
        ("(nothing)*", |ir, _| {
            let n = ir.seq(&[]);
            ir.repeat(n, 0, None)
        }),
        ("(optional a)*", |ir, _| {
            let a = ir.literal("a");
            let o = ir.repeat(a, 0, Some(1));
            ir.repeat(o, 0, None)
        }),
        ("(start of line)+", |ir, f| {
            let p = ir.position(PositionKind::StartOfLine(f));
            ir.repeat(p, 1, None)
        }),
        ("(end of line)*", |ir, f| {
            let p = ir.position(PositionKind::EndOfLine(f));
            ir.repeat(p, 0, None)
        }),
        ("((a*)*)*", |ir, _| {
            let mut n = ir.literal("a");
            for _ in 0..3 {
                n = ir.repeat(n, 0, None);
            }
            n
        }),
        ("((start of text)*(end of text)*)*", |ir, _| {
            let s = ir.position(PositionKind::StartOfText);
            let s = ir.repeat(s, 0, None);
            let e = ir.position(PositionKind::EndOfText);
            let e = ir.repeat(e, 0, None);
            let both = ir.seq(&[s, e]);
            ir.repeat(both, 0, None)
        }),
    ];
    for (name, f) in shapes {
        for extent in [Extent::Search, Extent::WholeText, Extent::EachLine(line)] {
            let p = pattern(extent, |ir| f(ir, line));
            let checked = accepted(&format!("{name} {extent:?}"), &p, base);
            let text = "aab\r\naa\raaa\n".repeat(100);
            // The expected answers, from the independent matcher.
            let expected: Vec<(usize, usize)> = all_matches(&p, &text, Policy::LeftmostLongest)
                .iter()
                .map(|w| (w.start, w.end))
                .collect();
            let (found, usage) = find(name, run_bound(&base), &checked, &text).unwrap();
            assert_eq!(
                found.map(|m| (m.span.start, m.span.end)),
                expected.first().copied(),
                "{name} {extent:?}: find"
            );
            if checked.allowed_operations().allows(Operation::FindAll) {
                let all = find_all(name, run_bound(&base), &checked, &text)
                    .map(|(found, _)| found)
                    .unwrap();
                let all: Vec<(usize, usize)> =
                    all.iter().map(|m| (m.span.start, m.span.end)).collect();
                assert_eq!(all, expected, "{name} {extent:?}: find_all");
            }
            let chars = text.chars().count() as u64;
            // `each line` searches once per line, each within the bound.
            let lines = if matches!(extent, Extent::EachLine(_)) {
                400
            } else {
                1
            };
            let bound = modelled_step_bound(checked.weighted_size(), chars + lines).unwrap();
            assert!(usage.steps <= bound, "{name}: {} > {bound}", usage.steps);
        }
    }
}

#[test]
fn malformed_arenas_and_unsupported_nodes() {
    let base = Limits::default();
    let raw = |kinds: Vec<NodeKind>, root: usize| {
        let mut ir = Ir::new();
        for kind in kinds {
            ir.add(kind);
        }
        ir.finish(NodeId(root), Extent::Search)
    };
    let empty = || NodeKind::Seq(Vec::new());
    let seq = |c: &[usize]| NodeKind::Seq(c.iter().map(|&i| NodeId(i)).collect());
    for (name, p) in [
        ("empty arena", raw(vec![], 0)),
        ("root out of range", raw(vec![empty()], usize::MAX)),
        ("a node that is its own child", raw(vec![seq(&[0])], 0)),
        ("a cycle of two", raw(vec![seq(&[1]), seq(&[0])], 1)),
        ("a forward reference", raw(vec![seq(&[1]), empty()], 0)),
        ("a dangling child", raw(vec![seq(&[usize::MAX])], 0)),
        ("a shared child", raw(vec![empty(), seq(&[0, 0])], 1)),
        (
            "a child shared by two parents",
            raw(vec![empty(), seq(&[0]), seq(&[0, 1])], 2),
        ),
        ("an orphan", raw(vec![empty(), empty()], 1)),
        ("a root with a parent", raw(vec![empty(), seq(&[0])], 0)),
        (
            "10^4 children that are one node",
            raw(vec![empty(), seq(&[0; 10_000])], 1),
        ),
        ("an empty choice", raw(vec![NodeKind::Choice(vec![])], 0)),
    ] {
        refused(name, &p, base, "SFX-IR-001");
    }
    // A chain of shared children would double at every level.
    let doubling = raw(
        std::iter::once(NodeKind::Literal {
            text: "a".into(),
            case: CaseMode::Exact,
        })
        .chain((0..60).map(|i| seq(&[i, i])))
        .collect(),
        60,
    );
    refused(
        "60-level doubling by sharing",
        &doubling,
        base,
        "SFX-IR-001",
    );

    for kind in [
        NotInM1::Empty,
        NotInM1::SameChoice,
        NotInM1::SameCount,
        NotInM1::RunSame,
        NotInM1::Param,
    ] {
        let p = raw(vec![NodeKind::NotInM1(kind)], 0);
        refused(&format!("{kind:?}"), &p, base, "SFX-M1-001");
    }
    // Kinds with a payload but no implementation: refused at the node, with
    // valid children under it.
    let leaf = || NodeKind::Literal {
        text: "a".into(),
        case: CaseMode::Exact,
    };
    for (kind, children) in [
        (NodeKind::Intersect(vec![NodeId(0), NodeId(1)]), 2),
        (NodeKind::Intersect(Vec::new()), 0),
    ] {
        let name = format!("{kind:?}");
        let mut nodes: Vec<NodeKind> = std::iter::repeat_with(leaf).take(children).collect();
        nodes.push(kind);
        refused(&name, &raw(nodes, children), base, "SFX-M1-001");
    }
    // `except` is built for a list of literals; anything else is refused.
    let excluded = NodeKind::Set {
        ranges: vec![(0, 0xD7FF)],
    };
    let except = NodeKind::Except {
        child: NodeId(0),
        excluded: NodeId(1),
    };
    let p = raw(vec![leaf(), excluded, except], 2);
    refused("except a set", &p, base, "SFX-M1-001");
    for case_mode in [CaseMode::AsciiFold, CaseMode::UnicodeSimpleFold] {
        let p = raw(
            vec![NodeKind::Literal {
                text: "\u{df}".into(),
                case: case_mode,
            }],
            0,
        );
        refused(&format!("{case_mode:?}"), &p, base, "SFX-M1-001");
    }
    let mut old = raw(vec![empty()], 0);
    old.ir_version = u32::MAX;
    refused("unknown IR version", &old, base, "SFX-IR-002");
    let mut first = raw(vec![empty()], 0);
    first.policies.match_policy = MatchPolicy::LeftmostFirst;
    refused("leftmost-first under reject", &first, base, "SFX-IR-007");
    let mut lazy = raw(vec![empty()], 0);
    lazy.policies.lazy_repetition = LazyRepetition::Allow;
    refused("lazy policy", &lazy, base, "SFX-M1-001");
    let lazy_node = raw(
        vec![
            empty(),
            NodeKind::Repeat {
                child: NodeId(0),
                min: 0,
                max: None,
                lazy: true,
            },
        ],
        1,
    );
    refused("a lazy node", &lazy_node, base, "SFX-IR-007");
}

#[test]
fn node_and_instruction_budgets_at_the_edge() {
    let base = Limits::default();
    let empties = |n: usize| {
        pattern(Extent::Search, |ir| {
            let c: Vec<NodeId> = (1..n).map(|_| ir.seq(&[])).collect();
            ir.seq(&c)
        })
    };
    accepted(
        "nodes exactly at the budget",
        &empties(base.max_ast_nodes),
        base,
    );
    refused(
        "nodes one past the budget",
        &empties(base.max_ast_nodes + 1),
        base,
        "SFX-LIM-002",
    );
    // A search program is the body and `Match`; three are reserved. A long
    // literal is slow for the checker (a state per character), not refused.
    let literal = |n: usize| pattern(Extent::Search, |ir| ir.literal(&"a".repeat(n)));
    let most = base.max_instructions as usize - 3;
    accepted("instructions exactly at the budget", &literal(most), base);
    refused(
        "instructions one past the budget",
        &literal(most + 1),
        base,
        "SFX-LIM-004",
    );
    refused("a 16 MiB literal", &literal(16 * MIB), base, "SFX-LIM-004");
}

// --- The ambiguity checker ---------------------------------------------------

fn optionals(n: usize) -> Pattern {
    pattern(Extent::Search, |ir| {
        let c: Vec<NodeId> = (0..n)
            .map(|_| {
                let x = ir.literal("x");
                ir.repeat(x, 0, Some(1))
            })
            .collect();
        ir.seq(&c)
    })
}

#[test]
fn checker_worst_cases() {
    let base = Limits::default();
    // Exponentially many parses, a polynomial product: but O(P^4) work.
    refused("x? times 64", &optionals(64), base, "SFX-LIM-007");
    let more = Limits {
        max_ambiguity_check_steps: 100_000_000,
        ..base
    };
    let checked = accepted("x? times 64, 10^8 steps", &optionals(64), more);
    let text = "x".repeat(10_000);
    assert_eq!(
        find("find on x? times 64", run_bound(&base), &checked, &text)
            .map(|(found, _)| found)
            .unwrap()
            .unwrap()
            .span,
        0..64
    );
    let checked = accepted("x? times 64, report", &reporting(optionals(64)), base);
    assert_eq!(
        *checked.ambiguity_analysis(),
        AmbiguityAnalysis::NotAnalysed
    );
    refused("x? times 2000", &optionals(2000), base, "SFX-LIM-007");

    // Blows up determinization; the product of two readers does not care.
    let blow = pattern(Extent::Search, |ir| {
        let either = |ir: &mut Ir| {
            let a = ir.literal("a");
            let b = ir.literal("b");
            ir.choice(&[a, b])
        };
        let first = either(ir);
        let first = ir.repeat(first, 0, None);
        let a = ir.literal("a");
        let last = either(ir);
        let last = ir.repeat(last, 20, Some(20));
        ir.seq(&[first, a, last])
    });
    let checked = accepted("(a|b)* a (a|b){20}", &blow, base);
    let text = "ab".repeat(20_000);
    let found = find("find on it", run_bound(&base), &checked, &text)
        .map(|(found, _)| found)
        .unwrap();
    // The longest match ends twenty scalars after the last `a` that has
    // twenty after it: the `a` at offset 39,978.
    assert_eq!(found.map(|m| m.span), Some(0..39_999));

    // Ambiguity whose shortest witness is long.
    let long = |n: usize| {
        pattern(Extent::Search, |ir| {
            let x = ir.literal(&"a".repeat(n));
            let y = ir.literal(&"a".repeat(n));
            ir.choice(&[x, y])
        })
    };
    let e = compiled("two equal 4000-letter branches", &long(4000), base).unwrap_err();
    assert_eq!(e.id.as_str(), "SFX-AMBIG-002");
    assert_eq!(e.ambiguity.unwrap().witness.len(), 4000);
    let short = Limits {
        max_ambiguity_check_steps: 10_000,
        ..base
    };
    refused("witness past the budget", &long(4000), short, "SFX-LIM-007");
    let small = Limits {
        max_ambiguity_check_bytes: 64 * KIB as u64,
        ..base
    };
    refused(
        "witness past the byte budget",
        &long(4000),
        small,
        "SFX-LIM-007",
    );

    // Many choices in a row, each pair of branches to be tried.
    let many = pattern(Extent::Search, |ir| {
        let c: Vec<NodeId> = (0..1000)
            .map(|_| {
                let a = ir.literal("a");
                let b = ir.literal("b");
                ir.choice(&[a, b])
            })
            .collect();
        ir.seq(&c)
    });
    let e = compiled("1000 choices in a row", &many, base);
    assert!(e.is_ok_and(|p| p.ambiguity_analysis() == &AmbiguityAnalysis::Unambiguous));
}

/// The bounds above carry tens of MiB of constants, which would hide a
/// checker that ignored its byte budget. So measure the checker **alone**:
/// compile once with no checker memory at all (which pays for validation and
/// lowering) and once with a small budget, on the same pattern, and look at
/// the increase in peak. It must follow the budget, not the pattern.
#[test]
fn the_checker_memory_follows_its_byte_budget() {
    // Each of these wants far more than the budgets below.
    let captured = pattern(Extent::Search, |ir| {
        let c: Vec<NodeId> = (0..200)
            .map(|i| {
                let x = ir.literal("x");
                let x = ir.capture(&format!("c{i}"), x);
                ir.repeat(x, 0, Some(1))
            })
            .collect();
        ir.seq(&c)
    });
    let long = pattern(Extent::Search, |ir| {
        let x = ir.literal(&"a".repeat(4000));
        let y = ir.literal(&"a".repeat(4000));
        ir.choice(&[x, y])
    });
    for (name, p, budgets) in [
        ("x? times 1000", optionals(1000), [MIB, 2 * MIB, 4 * MIB]),
        ("captured x? times 200", captured, [MIB, 2 * MIB, 4 * MIB]),
        ("4000-letter twins", long, [MIB, 2 * MIB, 4 * MIB]),
    ] {
        let peak = |bytes: usize| {
            let limits = Limits {
                max_ambiguity_check_steps: u64::MAX,
                max_ambiguity_check_bytes: bytes as u64,
                max_capture_slots: 1024,
                ..Limits::default()
            };
            let (result, peak) = case(&format!("{name}, {bytes} bytes"), 512 * MIB, || {
                let result = CheckedPattern::compile(&p, limits);
                let peak = PEAK.with(Cell::get).max(0) as usize;
                (show_compile(&result), (result, peak))
            });
            let e = result.expect_err(name);
            assert_eq!(e.id.as_str(), "SFX-LIM-007", "{name} at {bytes}: {e}");
            peak
        };
        let baseline = peak(0);
        for bytes in budgets {
            let grew = peak(bytes).saturating_sub(baseline);
            println!(
                "HOSTILE | {name} | checker budget {} KiB | grew {} KiB",
                bytes / KIB,
                grew / KIB
            );
            assert!(
                grew <= bytes + bytes / 4 + 32 * KIB,
                "{name}: {grew} bytes over a budget of {bytes}"
            );
            // And the measurement sees the checker at all.
            assert!(grew >= bytes / 8, "{name}: only {grew} of {bytes}");
        }
    }
}

// --- Input text --------------------------------------------------------------

fn star_a(extent: Extent) -> Pattern {
    pattern(extent, |ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, None)
    })
}

#[test]
fn ten_million_bytes() {
    let base = Limits::default();
    let text = "a".repeat(10_000_000);
    let checked = accepted("a*", &star_a(Extent::WholeText), base);
    assert_eq!(
        resource(find("10^7 bytes, default", BASE, &checked, &text).map(|(found, _)| found)),
        "InputBytes"
    );
    let limits = Limits {
        max_input_bytes: text.len(),
        max_decode_steps: 100_000_000,
        ..base
    };
    let checked = accepted("a*, big input", &star_a(Extent::WholeText), limits);
    let (found, usage) = find("10^7 bytes, a*", run_bound(&base), &checked, &text).unwrap();
    assert_eq!(found.unwrap().span, 0..text.len());
    assert!(usage.steps <= modelled_step_bound(checked.weighted_size(), 10_000_000).unwrap());

    let edge = accepted(
        "a*, 1 MiB",
        &star_a(Extent::WholeText),
        Limits {
            max_input_bytes: MIB,
            ..base
        },
    );
    let at = "a".repeat(MIB);
    assert!(is_match("exactly max_input_bytes", run_bound(&base), &edge, &at).unwrap());
    let past = "a".repeat(MIB + 1);
    assert_eq!(
        resource(is_match("one byte past", BASE, &edge, &past)),
        "InputBytes"
    );
}

#[test]
fn inputs_that_keep_every_thread_alive() {
    let base = Limits::default();
    // (a|aa)* b
    let p = pattern(Extent::Search, |ir| {
        let a = ir.literal("a");
        let aa = ir.literal("aa");
        let c = ir.choice(&[a, aa]);
        let s = ir.repeat(c, 0, None);
        let b = ir.literal("b");
        ir.seq(&[s, b])
    });
    // With no captures, the two ways to divide `aa` give the same result, and
    // no two branches match the same text: SafeX accepts it.
    accepted("(a|aa)* b", &p, base);
    let checked = accepted("(a|aa)* b, report", &reporting(p), base);
    let text = "a".repeat(MIB);
    let (found, usage) = find("10^6 a on (a|aa)* b", run_bound(&base), &checked, &text).unwrap();
    assert_eq!(found, None);
    assert!(usage.steps <= modelled_step_bound(checked.weighted_size(), MIB as u64).unwrap());
}

/// `.*[^A-Z]|[A-Z]`: each search reads to the end, then keeps one letter.
fn quadratic() -> Pattern {
    pattern(Extent::Search, |ir| {
        let any = anything(ir);
        let any = ir.repeat(any, 0, None);
        let other = ir.add(NodeKind::Set {
            ranges: vec![(0, 64), (91, 0xD7FF), (0xE000, 0x10_FFFF)],
        });
        let long = ir.seq(&[any, other]);
        let upper = ir.set(&[('A', 'Z')]);
        ir.choice(&[long, upper])
    })
}

/// `quadratic()` under `limits` with no room for the memo of dead states:
/// exactly the workspace one search needs.
fn forgetful(limits: Limits) -> CheckedPattern {
    let checked = accepted(".*[^A-Z]|[A-Z], for its size", &quadratic(), limits);
    let (_, usage) = checked.find_with_usage("A").expect("within budget");
    accepted(
        ".*[^A-Z]|[A-Z], no memo",
        &quadratic(),
        Limits {
            max_vm_workspace_bytes: usage.workspace_bytes,
            ..limits
        },
    )
}

/// The steps of `find_all` on `A x n`, checking every match on the way.
fn find_all_letters(name: &str, checked: &CheckedPattern, n: usize) -> Usage {
    let text = "A".repeat(n);
    let (all, usage) = find_all(
        &format!("{name} on A x {n}"),
        run_bound(&checked.limits()),
        checked,
        &text,
    )
    .unwrap();
    assert!(all
        .iter()
        .map(|m| m.span.clone())
        .eq((0..n).map(|i| i..i + 1)));
    usage
}

/// `find_all` used to read to the end of the text for every match. It now
/// remembers that those reads led nowhere: at most `3 x P x (N + 1)` steps
/// (SAFEX21 §5.2, modelled).
#[test]
fn iteration_is_linear_while_the_dead_states_fit() {
    let base = Limits {
        max_matches: 1_000_000,
        ..Limits::default()
    };
    let checked = accepted(".*[^A-Z]|[A-Z]", &quadratic(), base);
    let p = checked.weighted_size();
    let mut steps = Vec::new();
    for n in [250, 500, 1000, 2000, 100_000, 1_000_000] {
        let usage = find_all_letters("find_all", &checked, n);
        println!(
            "HOSTILE | linear n={n} | {} steps | {} decodes | {} memo bytes",
            usage.steps, usage.decode_steps, usage.memo_bytes
        );
        let bound = 3 * modelled_step_bound(p, n as u64).unwrap();
        assert!(usage.steps <= bound, "{} > {bound}", usage.steps);
        assert!(usage.memo_bytes + usage.workspace_bytes <= base.max_vm_workspace_bytes);
        steps.push(usage.steps);
    }
    // Twice the input, twice the work (not four times).
    assert!(steps[3] < 3 * steps[2], "{steps:?}");
    assert!(steps[5] < 11 * steps[4], "{steps:?}");
    // split and replace take the same path.
    let text = "A".repeat(100_000);
    let pieces = split("split A x 10^5", run_bound(&base), &checked, &text).unwrap();
    assert_eq!(pieces.len(), 100_001);
    let out = replace("replace A x 10^5", run_bound(&base), &checked, &text, &[]);
    assert_eq!(out.as_deref(), Ok(""));
}

/// With no room to remember anything the old behaviour is back, step for
/// step, and ends in a typed error, never in a different answer.
#[test]
fn quadratic_iteration_without_memory_ends_in_a_typed_error() {
    let base = Limits::default();
    let checked = forgetful(base);
    let mut steps = Vec::new();
    for n in [250, 500, 1000, 2000] {
        let usage = find_all_letters("forgetful find_all", &checked, n);
        assert_eq!(usage.memo_bytes, 0);
        let bound = modelled_iteration_step_bound(checked.weighted_size(), n as u64).unwrap();
        assert!(usage.steps <= bound);
        println!("HOSTILE | quadratic n={n} | {} steps", usage.steps);
        steps.push(usage.steps);
    }
    // The recorded behaviour: doubling the input about quadruples the work.
    assert_eq!(steps, [283_627, 1_129_752, 4_509_502, 18_019_002]);
    let small = Limits {
        max_iteration_steps: 1_000_000,
        ..base
    };
    let checked = forgetful(small);
    let text = "A".repeat(100_000);
    for (name, result) in [
        (
            "find_all",
            find_all("find_all A x 10^5", run_bound(&small), &checked, &text)
                .map(|(found, _)| found)
                .map(drop),
        ),
        (
            "split",
            split("split A x 10^5", run_bound(&small), &checked, &text).map(drop),
        ),
        (
            "replace",
            replace("replace A x 10^5", run_bound(&small), &checked, &text, &[]).map(drop),
        ),
    ] {
        assert_eq!(resource(result), "IterationSteps", "{name}");
    }
    // Under the default step budgets the decode budget stops a long text.
    let checked = forgetful(base);
    let result = find_all(
        "find_all A x 10^5, default",
        run_bound(&base),
        &checked,
        &text,
    )
    .map(|(found, _)| found);
    assert_eq!(resource(result), "DecodeSteps");
}

// --- Trying to blow up the mark store ----------------------------------------

/// `find_all` under watch, with the memo's peak checked against its room.
fn marked(name: &str, checked: &CheckedPattern, text: &str) -> (Result<usize, MatchError>, Usage) {
    let limits = checked.limits();
    let result = operate(
        name,
        run_bound(&limits),
        |&(_, usage)| spent(usage),
        || {
            checked
                .find_all_with_usage(text)
                .map(|(all, usage)| (all.len(), usage))
        },
    );
    match result {
        Ok((count, usage)) => {
            println!(
                "HOSTILE | {name} | {} steps | {} memo bytes",
                usage.steps, usage.memo_bytes
            );
            assert!(usage.memo_bytes + usage.workspace_bytes <= limits.max_vm_workspace_bytes);
            (Ok(count), usage)
        }
        Err(e) => (Err(e), Usage::default()),
    }
}

/// `.*`, then a fixed run, then `!`; or one letter `a`. Every search reads to
/// the end with a thread at every step of the run.
fn wide_dead_states(width: u32) -> Pattern {
    pattern(Extent::Search, |ir| {
        let any = anything(ir);
        let any = ir.repeat(any, 0, None);
        let more = anything(ir);
        let more = ir.repeat(more, 0, Some(width));
        let stop = ir.literal("!");
        let long = ir.seq(&[any, more, stop]);
        let a = ir.literal("a");
        ir.choice(&[long, a])
    })
}

/// A word of `length` letters repeated, then `!`; or one letter. The one live
/// state moves to a new instruction at every offset: one mark per table
/// entry, the sparsest the store can be.
fn sparse_dead_states(length: usize) -> Pattern {
    pattern(Extent::Search, |ir| {
        let word = ir.literal(&"a".repeat(length));
        let words = ir.repeat(word, 0, None);
        let stop = ir.literal("!");
        let long = ir.seq(&[words, stop]);
        let a = ir.literal("a");
        ir.choice(&[long, a])
    })
}

#[test]
fn the_mark_store_stays_within_the_workspace() {
    let base = Limits {
        max_matches: 1_000_000,
        ..Limits::default()
    };
    // Each search here is at its own point in the word, so the states one
    // recorded are not the next one's: a hundred searches read the whole text
    // before the marks cover it. Linear still, but the factor is the length of
    // the word, and the decode budget is what says so.
    let sparse = reporting(sparse_dead_states(100));
    let checked = accepted("sparse marks", &sparse, base);
    let (found, _) = marked("sparse marks, 10^5", &checked, &"a".repeat(100_000));
    assert_eq!(resource(found), "DecodeSteps");
    let long = Limits {
        max_decode_steps: 100_000_000,
        ..base
    };
    let checked = accepted("sparse marks, more decoding", &sparse, long);
    let (found, usage) = marked("sparse marks, 10^5 allowed", &checked, &"a".repeat(100_000));
    assert_eq!(found, Ok(100_000));
    let p = checked.weighted_size();
    assert!(usage.steps <= 3 * modelled_step_bound(p, 100_000).unwrap());
    assert!(usage.decode_steps <= (p + 2) * 100_001);
    // Wide: hundreds of distinct dead states at every offset.
    let checked = accepted("wide marks", &reporting(wide_dead_states(200)), base);
    let (found, _) = marked("wide marks, 2 x 10^4", &checked, &"a".repeat(20_000));
    assert_eq!(found, Ok(20_000));
    // Too wide and long for the memory: the marks stop, the meter answers.
    let small = Limits {
        max_vm_workspace_bytes: 1 << 20,
        ..base
    };
    let checked = accepted(
        "wide marks, 1 MiB",
        &reporting(wide_dead_states(200)),
        small,
    );
    let (found, _) = marked("wide marks, 1 MiB", &checked, &"a".repeat(200_000));
    assert_eq!(resource(found), "IterationSteps");
    let (found, usage) = marked("wide marks, 1 MiB, short", &checked, &"a".repeat(2_000));
    assert_eq!(found, Ok(2_000));
    assert!(usage.memo_bytes > 0);
}

#[test]
fn an_empty_match_at_every_position() {
    let base = Limits::default();
    let p = pattern(Extent::Search, |ir| ir.seq(&[]));
    let text = "a".repeat(DEEP);
    let checked = accepted("nothing", &p, base);
    assert_eq!(
        resource(
            find_all("10^6 empty matches", run_bound(&base), &checked, &text)
                .map(|(found, _)| found)
        ),
        "Matches"
    );
    let limits = Limits {
        max_matches: 2 * DEEP,
        max_template_parts: 8,
        ..base
    };
    let checked = accepted("nothing, many", &p, limits);
    let all = find_all("10^6 + 1 empty matches", run_bound(&base), &checked, &text)
        .map(|(found, _)| found);
    let all = all.unwrap();
    assert!(all
        .iter()
        .map(|m| m.span.clone())
        .eq((0..=DEEP).map(|i| i..i)));
    let tight = Limits {
        max_result_bytes: MIB,
        ..limits
    };
    let checked = accepted("nothing, 1 MiB results", &p, tight);
    let result = find_all(
        "empty matches, 1 MiB results",
        run_bound(&tight),
        &checked,
        &text,
    )
    .map(|(found, _)| found);
    assert_eq!(resource(result), "ResultBytes");
}

#[test]
fn a_million_empty_lines() {
    let base = Limits::default();
    let line = Extent::EachLine(LineFamily::Safex);
    let text = "\n".repeat(DEEP);
    let empty = accepted("empty line", &pattern(line, |ir| ir.seq(&[])), base);
    assert_eq!(
        resource(
            find_all("10^6 empty lines", run_bound(&base), &empty, &text).map(|(found, _)| found)
        ),
        "Matches"
    );
    let many = Limits {
        max_matches: 2 * DEEP,
        ..base
    };
    let empty = accepted("empty line, many", &pattern(line, |ir| ir.seq(&[])), many);
    let all = find_all("10^6 + 1 matching lines", run_bound(&base), &empty, &text)
        .map(|(found, _)| found);
    let all = all.unwrap();
    assert!(all
        .iter()
        .map(|m| m.span.clone())
        .eq((0..=DEEP).map(|i| i..i)));
    let a = accepted("a line", &pattern(line, |ir| ir.literal("a")), base);
    assert!(!is_match("10^6 lines, none matching", run_bound(&base), &a, &text).unwrap());
}

#[test]
fn line_breaks_and_scalars_at_the_boundaries() {
    let base = Limits::default();
    let line = Extent::EachLine(LineFamily::Safex);
    let any_line = pattern(line, |ir| {
        let any = anything(ir);
        ir.repeat(any, 0, None)
    });
    let checked = accepted("whole line", &any_line, base);
    let text = "\r\ne\u{301}\r\u{10FFFF}\n\r\r\n\n\u{301}";
    let all = find_all(
        "CR, LF, CR LF, marks, U+10FFFF",
        run_bound(&base),
        &checked,
        text,
    )
    .map(|(found, _)| found)
    .unwrap();
    let lines: Vec<&str> = all.iter().map(|m| &text[m.span.clone()]).collect();
    assert_eq!(lines, ["", "e\u{301}", "\u{10FFFF}", "", "", "", "\u{301}"]);
    // The point between CR and LF is not a line boundary.
    let between = pattern(Extent::Search, |ir| {
        let cr = ir.literal("\r");
        let start = ir.position(PositionKind::StartOfLine(LineFamily::Safex));
        ir.seq(&[cr, start])
    });
    let checked = accepted("CR then start of line", &between, base);
    let found = find_all(
        "lone CR against CR LF",
        run_bound(&base),
        &checked,
        "\r\n\r\ra\r",
    )
    .map(|(found, _)| found)
    .unwrap();
    let spans: Vec<_> = found.into_iter().map(|m| m.span).collect();
    assert_eq!(spans, [2..3, 3..4, 5..6]);
}

// --- Operations --------------------------------------------------------------

fn letter_a() -> Pattern {
    pattern(Extent::Search, |ir| ir.literal("a"))
}

#[test]
fn a_million_matches() {
    let base = Limits::default();
    let text = "a".repeat(DEEP);
    let limits = |max_matches| Limits {
        max_matches,
        ..base
    };
    let at = accepted("a", &letter_a(), limits(DEEP));
    let under = accepted("a, one fewer", &letter_a(), limits(DEEP - 1));
    let pieces = split(
        "split into 10^6 + 1 empty pieces",
        run_bound(&base),
        &at,
        &text,
    )
    .unwrap();
    assert_eq!(pieces.len(), DEEP + 1);
    assert!(pieces.iter().all(|p| p.is_empty()));
    for result in [
        find_all(
            "max_matches passed: find_all",
            run_bound(&base),
            &under,
            &text,
        )
        .map(|(found, _)| found)
        .map(drop),
        split("max_matches passed: split", run_bound(&base), &under, &text).map(drop),
        replace(
            "max_matches passed: replace",
            run_bound(&base),
            &under,
            &text,
            &[],
        )
        .map(drop),
    ] {
        assert_eq!(resource(result), "Matches");
    }
    let tight = Limits {
        max_result_bytes: 64 * KIB,
        max_matches: DEEP,
        ..base
    };
    let small = accepted("a, small results", &letter_a(), tight);
    let result = split(
        "split with 64 KiB results",
        run_bound(&tight),
        &small,
        &text,
    );
    assert_eq!(resource(result), "ResultBytes");
}

#[test]
fn templates_with_a_million_parts() {
    let base = Limits::default();
    let checked = accepted("a", &letter_a(), base);
    let parts = vec![TemplatePart::Literal("x".into()); DEEP];
    assert_eq!(
        resource(replace("10^6 parts, default", BASE, &checked, "a", &parts)),
        "TemplateParts"
    );
    let limits = Limits {
        max_template_parts: 2 * DEEP,
        ..base
    };
    let checked = accepted("a, big templates", &letter_a(), limits);
    // The resolved list is 32 bytes a part, under the parts budget.
    let template_bound = run_bound(&base) + 128 * DEEP;
    let out = replace("10^6 literal parts", template_bound, &checked, "a", &parts);
    assert_eq!(out.unwrap(), "x".repeat(DEEP));
    let empty = vec![TemplatePart::Literal(String::new()); DEEP];
    let text = "a".repeat(1000);
    let result = replace(
        "10^6 empty parts, 1000 matches",
        template_bound,
        &checked,
        &text,
        &empty,
    );
    assert_eq!(resource(result), "IterationSteps");
    let mut unknown = empty;
    unknown.push(TemplatePart::Capture(vec!["nope".into()]));
    assert_eq!(
        replace(
            "unknown name after 10^6 parts",
            template_bound,
            &checked,
            "a",
            &unknown
        ),
        Err(MatchError::UnknownCapture { part: DEEP })
    );
}

/// A template is data: nothing in a literal is read as a reference.
#[test]
fn template_text_that_looks_like_syntax_stays_literal() {
    let base = Limits::default();
    let checked = accepted("a", &letter_a(), base);
    let text = "$0 $1 $& ${x} \\1 \\g<0> %s {{x}}";
    let out = replace(
        "$-like literals",
        run_bound(&base),
        &checked,
        "a",
        &[TemplatePart::Literal(text.into())],
    );
    assert_eq!(out.unwrap(), text);
}

/// Literal parts must not be copied beyond what the output budget allows,
/// whether or not anything matches.
#[test]
fn large_template_literals_are_not_copied_past_the_output_budget() {
    let limits = Limits {
        max_output_bytes: MIB,
        ..Limits::default()
    };
    let checked = accepted("a", &letter_a(), limits);
    let parts = vec![TemplatePart::Literal("x".repeat(MIB)); 64];
    let bound = BASE + 4 * MIB;
    let out = replace(
        "64 MiB of literals, no match",
        bound,
        &checked,
        "zzz",
        &parts,
    );
    assert_eq!(out.unwrap(), "zzz");
    let result = replace(
        "64 MiB of literals, one match",
        run_bound(&limits),
        &checked,
        "a",
        &parts,
    );
    assert_eq!(resource(result), "OutputBytes");
}

#[test]
fn replacement_output_cannot_be_amplified() {
    let base = Limits::default();
    let p = pattern(Extent::Search, |ir| {
        let any = anything(ir);
        let any = ir.repeat(any, 1, None);
        ir.capture("x", any)
    });
    let checked = accepted("(x: any+)", &p, base);
    let text = "a".repeat(MIB);
    let parts = vec![TemplatePart::Capture(vec!["x".into()]); 4096];
    let result = replace(
        "4096 copies of 1 MiB",
        run_bound(&base),
        &checked,
        &text,
        &parts,
    );
    assert_eq!(resource(result), "OutputBytes");
}

/// The measurement itself must be able to fail.
#[test]
fn the_allocator_counts_what_a_case_allocates() {
    let peak = std::thread::spawn(|| {
        LIVE.with(|l| l.set(0));
        PEAK.with(|p| p.set(0));
        let v = std::hint::black_box(vec![1_u8; 3 * MIB]);
        drop(v);
        PEAK.with(Cell::get)
    })
    .join()
    .unwrap();
    assert!(peak >= 3 * MIB as isize, "{peak}");
    let over = std::panic::catch_unwind(|| {
        case("an allocation past its bound", MIB, || {
            let v = std::hint::black_box(vec![1_u8; 2 * MIB]);
            (format!("{} bytes", v.len()), ())
        });
    });
    assert!(over.is_err(), "the bound was not enforced");
}

// --- Budgets at their extremes -----------------------------------------------

/// Set one budget at a time to 0, 1 and its maximum. Whatever happens must be
/// a result or a typed error, never a panic or an overflow.
#[test]
fn every_budget_at_zero_one_and_the_maximum() {
    let set: [fn(&mut Limits, u64); 21] = [
        |l, v| l.max_ast_nodes = size(v),
        |l, v| l.max_nesting_depth = size(v),
        |l, v| l.max_class_ranges = size(v),
        |l, v| l.max_name_bytes = size(v),
        |l, v| l.max_repeat = u32::try_from(v).unwrap_or(u32::MAX),
        |l, v| l.max_capture_slots = size(v),
        |l, v| l.max_compile_steps = v,
        |l, v| l.max_instructions = v,
        |l, v| l.max_ambiguity_check_steps = v,
        |l, v| l.max_ambiguity_check_bytes = v,
        |l, v| l.max_program_bytes = v,
        |l, v| l.max_input_bytes = size(v),
        |l, v| l.max_decode_steps = v,
        |l, v| l.max_match_steps = v,
        |l, v| l.max_live_threads = size(v),
        |l, v| l.max_vm_workspace_bytes = v,
        |l, v| l.max_iteration_steps = v,
        |l, v| l.max_matches = size(v),
        |l, v| l.max_output_bytes = size(v),
        |l, v| l.max_result_bytes = size(v),
        |l, v| l.max_template_parts = size(v),
    ];
    let p = pattern(Extent::Search, |ir| {
        let a = ir.set(&[('a', 'b')]);
        let a = ir.repeat(a, 1, Some(3));
        let a = ir.capture("x", a);
        let c = ir.literal("c");
        ir.seq(&[a, c])
    });
    let template = [
        TemplatePart::Capture(vec!["x".into()]),
        TemplatePart::Literal("-".into()),
    ];
    let text = "abc xx bac";
    case("21 budgets x {0, 1, max}", 16 * MIB, || {
        let mut tried = 0;
        for set in set {
            for v in [0, 1, u64::MAX] {
                let mut limits = Limits::default();
                set(&mut limits, v);
                tried += 1;
                let Ok(checked) = CheckedPattern::compile(&p, limits) else {
                    continue;
                };
                let _ = checked.is_match(text);
                let _ = checked.find(text);
                let _ = checked.find_all(text);
                let _ = checked.split(text);
                let _ = checked.replace(text, &template);
            }
        }
        (format!("{tried} settings"), ())
    });
    // And all of them at the maximum at once.
    let mut limits = Limits::default();
    for set in set {
        set(&mut limits, u64::MAX);
    }
    case("all budgets at the maximum", 16 * MIB, || {
        let checked = CheckedPattern::compile(&p, limits).expect("compiles");
        let out = checked.replace(text, &template);
        assert_eq!(out.as_deref(), Ok("ab- xx ba-"));
        (show(&out), ())
    });
}

fn size(v: u64) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX)
}

/// One match and a long read past it: almost everything allocated is the
/// memo, so the measured peak shows that its charge covers it.
#[test]
fn the_mark_charge_covers_its_allocations() {
    for (name, width, n) in [("narrow", 0, 1_000_000), ("wide", 200, 20_000)] {
        let p = reporting(wide_dead_states(width));
        let checked = accepted(name, &p, Limits::default());
        let text = format!("a{}", "x".repeat(n));
        let (usage, peak) = case(&format!("{name}: one match, marks"), 80 * MIB, || {
            let started = Instant::now();
            let r = checked.find_all_with_usage(&text);
            let time = started.elapsed();
            let peak = PEAK.with(Cell::get) as u64;
            let summary = r.map(|(all, usage)| (all.len(), usage));
            pace(
                name,
                time,
                summary
                    .as_ref()
                    .map_or_else(spent_before, |&(_, u)| spent(u)),
            );
            (show(&summary), (summary, peak))
        });
        let (matches, usage) = usage.expect("within budget");
        assert_eq!(matches, 1);
        let charged = usage.workspace_bytes + usage.memo_bytes;
        println!("HOSTILE | {name} marks | measured {peak} of {charged} charged");
        assert!(usage.memo_bytes > MIB as u64 / 8, "{usage:?}");
        assert!(peak <= charged + BASE as u64, "{peak} > {charged}");
    }
}

// --- `text up to` ------------------------------------------------------------

/// Each stop table may add this much to a whole call: its automaton reads
/// every scalar at most once.
fn scan_bound(weighted: u64, scalars: u64, searches_bound: u64) -> u64 {
    searches_bound.saturating_add((scalars + 1) * (4 + weighted.min(64)))
}

#[test]
fn text_up_to_reads_a_megabyte_once() {
    let base = Limits::default();
    let text = "a".repeat(1 << 20);
    let scalars = text.len() as u64;
    // No stop anywhere, with a stop that almost begins at every position.
    for (name, stop) in [("no stop", "b"), ("almost a stop everywhere", "aaaaaaab")] {
        let p = pattern(Extent::Search, |ir| ir.scan_up_to(&[stop], true));
        let checked = accepted(name, &p, base);
        let (found, usage) = find(name, run_bound(&base), &checked, &text).unwrap();
        assert!(found.is_none());
        assert!(usage.decode_steps <= 2 * (scalars + 1), "{usage:?}");
        let one = modelled_step_bound(checked.weighted_size(), scalars).unwrap();
        let bound = scan_bound(checked.weighted_size(), scalars, one);
        assert!(usage.steps <= bound, "{name}: {} > {bound}", usage.steps);
    }
}

#[test]
fn text_up_to_with_a_stop_at_every_position() {
    let base = Limits::default();
    let text = "a".repeat(100_000);
    let p = pattern(Extent::Search, |ir| ir.scan_up_to(&["a"], true));
    let checked = accepted("a stop everywhere", &p, base);
    let all = find_all("a stop everywhere", run_bound(&base), &checked, &text)
        .map(|(found, _)| found)
        .unwrap();
    assert_eq!(all.len(), 100_000);
}

/// Every match of `x` leaves behind a scan that runs to the end of the text
/// and finds nothing. The memo and the shared scanner keep the whole
/// iteration linear.
#[test]
fn text_up_to_does_not_rescan_between_searches() {
    let base = Limits::default();
    let mut steps = Vec::new();
    for n in [25_000, 50_000] {
        let text = "x".repeat(n);
        let p = pattern(Extent::Search, |ir| {
            let x = ir.literal("x");
            let scan = ir.scan_up_to(&["zz"], false);
            let z = ir.literal("zz");
            let long = ir.seq(&[x, scan, z]);
            let x = ir.literal("x");
            ir.choice(&[long, x])
        });
        let checked = accepted("a scan that never stops", &p, base);
        let (all, usage) =
            find_all("a scan that never stops", run_bound(&base), &checked, &text).unwrap();
        assert_eq!(all.len(), n);
        steps.push(usage.steps);
    }
    assert!(steps[1] < 3 * steps[0], "not linear: {steps:?}");
}

/// The M1 review finding: one very long stop, asked about at every position of
/// 1 MiB. The longest stop's length was recomputed over all the automaton's
/// states at each of them, and none of that was metered: 16 s for about 3
/// million steps.
#[test]
fn a_long_stop_costs_no_more_at_each_position() {
    let base = Limits::default();
    let stop = "a".repeat(131_000);
    let text = "b".repeat(MIB);
    for policy in [MatchPolicy::LeftmostFirst, MatchPolicy::LeftmostLongest] {
        let name = format!("a 131000-letter stop, {policy:?}");
        let mut p = reporting(pattern(Extent::Search, |ir| ir.scan_up_to(&[&stop], false)));
        p.policies.match_policy = policy;
        let checked = accepted(&name, &p, base);
        let started = Instant::now();
        let (found, usage) = find(&name, run_bound(&base), &checked, &text).unwrap();
        let time = started.elapsed();
        assert!(found.is_none());
        println!(
            "HOSTILE | {name} | {} steps | {} decodes",
            usage.steps, usage.decode_steps
        );
        assert!(time <= LONG_STOP_CEILING, "{name}: took {time:?}");
        // Per byte: the automaton reads it once (column search and lookup,
        // 2 steps) and one thread stands at the scan (1 step). Both read it.
        let n = text.len() as u64;
        assert_eq!((usage.steps, usage.decode_steps), (3 * n, 2 * n), "{name}");
    }
}

// --- Windows -----------------------------------------------------------------

/// The longest window, open at every position: the meter counts all of its
/// work, so a large input is a typed error and a small one is answered.
#[test]
fn the_longest_window_at_every_position() {
    let base = Limits::default();
    for behind in [false, true] {
        let name = if behind { "after 256" } else { "before 256" };
        let p = pattern(Extent::Search, |ir| {
            let a = ir.literal("a");
            let many = ir.repeat(a, 256, Some(256));
            let b = ir.literal("b");
            let (first, second) = if behind { (b, many) } else { (many, b) };
            let far = ir.seq(&[first, second]);
            let window = ir.context(behind, false, far);
            let x = ir.literal("a");
            ir.seq(&[window, x])
        });
        // 257 characters is one more than a window may match.
        refused(name, &p, base, "SFX-LIM-003");
        let p = pattern(Extent::Search, |ir| {
            let a = ir.literal("a");
            let many = ir.repeat(a, 255, Some(255));
            let b = ir.literal("b");
            let (first, second) = if behind { (b, many) } else { (many, b) };
            let far = ir.seq(&[first, second]);
            let window = ir.context(behind, false, far);
            let x = ir.literal("a");
            ir.seq(&[window, x])
        });
        let checked = accepted(name, &p, base);
        let long = "a".repeat(1 << 20);
        let r = find(name, run_bound(&base), &checked, &long).map(|(found, _)| found);
        assert_eq!(resource(r), "MatchSteps", "{name}");
        let short = "a".repeat(2_000);
        let (found, usage) = find(name, run_bound(&base), &checked, &short).unwrap();
        assert!(found.is_none());
        let bound = modelled_step_bound(checked.weighted_size(), 2_000).unwrap();
        assert!(usage.steps <= bound, "{name}: {} > {bound}", usage.steps);
    }
}

#[test]
fn word_boundaries_over_a_megabyte() {
    let base = Limits::default();
    let p = pattern(Extent::Search, |ir| {
        let start = ir.position(PositionKind::WordBoundary);
        let word = ir.literal("zz");
        let end = ir.position(PositionKind::WordBoundary);
        ir.seq(&[start, word, end])
    });
    let checked = accepted("whole word", &p, base);
    let text = "a é\r\n_".repeat((1 << 20) / 7);
    let (all, usage) = find_all("whole word", run_bound(&base), &checked, &text).unwrap();
    assert!(all.is_empty());
    let bound = modelled_step_bound(checked.weighted_size(), text.chars().count() as u64).unwrap();
    assert!(usage.steps <= bound, "{} > {bound}", usage.steps);
}

// --- Leftmost-first ----------------------------------------------------------

/// The higher-priority branch reads to the end of the text and fails, at every
/// start. The memo keeps `find_all` linear under this policy too.
#[test]
fn leftmost_first_iteration_stays_linear() {
    let base = Limits::default();
    let mut steps = Vec::new();
    for n in [25_000, 50_000] {
        let mut p = reporting(pattern(Extent::Search, |ir| {
            let a = ir.literal("a");
            let many = ir.repeat(a, 0, None);
            let b = ir.literal("b");
            let long = ir.seq(&[many, b]);
            let short = ir.literal("a");
            ir.choice(&[long, short])
        }));
        p.policies.match_policy = MatchPolicy::LeftmostFirst;
        let checked = accepted("a*b|a leftmost-first", &p, base);
        let text = "a".repeat(n);
        let (all, usage) =
            find_all("a*b|a leftmost-first", run_bound(&base), &checked, &text).unwrap();
        assert_eq!(all.len(), n);
        steps.push(usage.steps);
    }
    assert!(steps[1] < 3 * steps[0], "not linear: {steps:?}");
}

// --- `the same text as` --------------------------------------------------------

/// `(x: a{min,max}) "." same x`.
fn doubled(extent: Extent, min: u32, max: u32) -> Pattern {
    pattern(extent, |ir| {
        let a = ir.literal("a");
        let x = ir.repeat(a, min, Some(max));
        let x = ir.capture("x", x);
        let dot = ir.literal(".");
        let same = ir.same_text("x");
        ir.seq(&[x, dot, same])
    })
}

/// A capture of 1 MiB cannot be asked for: the bound is derived from the
/// capture, and the program that could hold it is past every budget. The
/// longest the default limit allows, and a much longer one, compare right.
#[test]
fn equality_on_the_longest_captures() {
    let base = Limits::default();
    let huge = pattern(Extent::WholeText, |ir| {
        let a = ir.literal("a");
        let inner = ir.repeat(a, 1024, Some(1024));
        let x = ir.repeat(inner, 1024, Some(1024));
        let x = ir.capture("x", x);
        let same = ir.same_text("x");
        ir.seq(&[x, same])
    });
    refused("a 1 MiB capture", &huge, base, "SFX-LIM-004");
    refused(
        "one past max_same_text_length",
        &doubled(Extent::WholeText, 0, base.max_same_text_length + 1),
        base,
        "SFX-PRIM-005",
    );
    // The derivation check and the search after it share one budget, and at
    // this length the two together need more than the default.
    let long = Limits {
        max_same_text_length: 16_000,
        max_repeat: 16_000,
        max_ambiguity_check_steps: 2 * base.max_ambiguity_check_steps,
        max_ambiguity_check_bytes: 2 * base.max_ambiguity_check_bytes,
        ..base
    };
    for (name, limits, k) in [
        ("K = max", base, base.max_same_text_length as usize),
        ("K = 16000", long, 16_000),
    ] {
        let checked = accepted(name, &doubled(Extent::WholeText, 0, k as u32), limits);
        let half = "a".repeat(k);
        let text = format!("{half}.{half}");
        assert_eq!(
            is_match(name, run_bound(&limits), &checked, &text),
            Ok(true)
        );
        let off = format!("{half}.{}", &half[1..]);
        assert_eq!(
            is_match(name, run_bound(&limits), &checked, &off),
            Ok(false)
        );
    }
    // 1 MiB of lines, each compared in full.
    let checked = accepted(
        "each line, K = max",
        &doubled(Extent::EachLine(LineFamily::Safex), 0, 1024),
        base,
    );
    let half = "a".repeat(1_000);
    let line = format!("{half}.{}b\n", &half[1..]);
    let text = line.repeat(MIB / line.len());
    assert_eq!(
        is_match("1 MiB of near misses", run_bound(&base), &checked, &text),
        Ok(false)
    );
}

/// `a* (x: a{k}) same x` at the start keeps `k` comparisons going at every
/// position. The meter counts each, so a long input is a typed error, in time
/// that follows the units charged. At the longest capture allowed, the check
/// that everything before `x` reads one way runs out of budget, and the
/// pattern is refused.
#[test]
fn equality_with_every_comparison_distance_live() {
    let base = Limits::default();
    let behind_any = |k| {
        pattern(Extent::AtStart, |ir| {
            let a = ir.literal("a");
            let any = ir.repeat(a, 0, None);
            let a = ir.literal("a");
            let x = ir.repeat(a, k, Some(k));
            let x = ir.capture("x", x);
            let same = ir.same_text("x");
            ir.seq(&[any, x, same])
        })
    };
    refused(
        "a* (x: a{1024}) same x",
        &behind_any(base.max_same_text_length),
        base,
        "SFX-LIM-007",
    );
    let k = 256;
    let p = behind_any(k);
    let checked = accepted("a* (x: a{256}) same x", &p, base);
    let short = "a".repeat(4 * k as usize);
    let (found, usage) = find("k live comparisons", run_bound(&base), &checked, &short).unwrap();
    assert_eq!(found.map(|m| m.span), Some(0..short.len()));
    assert!(usage.peak_threads > k as usize / 2, "{usage:?}");
    let chars = short.len() as u64;
    assert!(usage.steps <= modelled_step_bound(checked.weighted_size(), chars).unwrap());
    let text = "a".repeat(MIB);
    let result = find(
        "k live comparisons, 1 MiB",
        run_bound(&base),
        &checked,
        &text,
    );
    assert_eq!(resource(result), "MatchSteps");
    // With too little workspace the states are refused, not dropped.
    let tight = Limits {
        max_vm_workspace_bytes: find_usage_bytes(&checked),
        ..base
    };
    let checked = accepted("little workspace", &p, tight);
    let result = find("little workspace", run_bound(&tight), &checked, &short);
    assert_eq!(resource(result), "WorkspaceBytes");
}

/// The bytes a search of nothing needs.
fn find_usage_bytes(checked: &CheckedPattern) -> u64 {
    let (_, usage) = checked.find_with_usage("").expect("within budget");
    usage.workspace_bytes + 4_096
}

/// Hundreds of comparisons in a row; thousands are refused at compile time.
#[test]
fn many_equalities() {
    let base = Limits::default();
    let many = |n: usize, extent| {
        pattern(extent, |ir| {
            let x = ir.literal("ab");
            let mut steps = vec![ir.capture("x", x)];
            for _ in 0..n {
                steps.push(ir.same_text("x"));
            }
            ir.seq(&steps)
        })
    };
    let checked = accepted("1000 comparisons", &many(1_000, Extent::WholeText), base);
    let text = "ab".repeat(1_001);
    assert_eq!(
        is_match("1000 comparisons", run_bound(&base), &checked, &text),
        Ok(true)
    );
    let e = compiled(
        "10^5 comparisons",
        &many(100_000, Extent::WholeText),
        wide(),
    )
    .expect_err("too large");
    assert!(e.id.as_str().starts_with("SFX-LIM-"), "{e}");
}

/// `(x: a{1,64}) "." (same x ".")*` over 1 MiB, and the same loop over an
/// empty capture, which must not spin.
#[test]
fn equality_inside_a_repetition() {
    let base = Limits::default();
    let looped = |min, max| {
        pattern(Extent::WholeText, move |ir| {
            let a = ir.literal("a");
            let x = ir.repeat(a, min, Some(max));
            let x = ir.capture("x", x);
            let dot = ir.literal(".");
            let same = ir.same_text("x");
            let dot2 = ir.literal(".");
            let item = ir.seq(&[same, dot2]);
            let items = ir.repeat(item, 0, None);
            ir.seq(&[x, dot, items])
        })
    };
    let checked = accepted("(same x .)*", &looped(1, 64), base);
    let item = format!("{}.", "a".repeat(63));
    let text = item.repeat(MIB / item.len());
    assert_eq!(
        is_match("1 MiB of repeats", run_bound(&base), &checked, &text),
        Ok(true)
    );
    let checked = accepted("(same nothing .)*", &looped(0, 0), base);
    let text = format!(".{}", ".".repeat(MIB - 1));
    assert_eq!(
        is_match("1 MiB of empty repeats", run_bound(&base), &checked, &text),
        Ok(true)
    );
}

// --- `nested` --------------------------------------------------------------------

fn parens(extent: Extent, depth: u32) -> Pattern {
    pattern(extent, |ir| {
        let content = anything(ir);
        ir.nested('(', ')', depth, content)
    })
}

/// At the depth limit on 1 MiB: balanced text is matched, one level too deep
/// is not, and a text that opens a new attempt at every position stays within
/// the meter. One level past the limit is refused when compiled.
#[test]
fn nesting_at_the_depth_limit_on_a_megabyte() {
    let base = Limits::default();
    let max = base.max_nesting_depth_match;
    refused(
        "nested, one past the depth limit",
        &parens(Extent::Search, max + 1),
        base,
        "SFX-LIM-003",
    );
    let unlimited = Limits {
        max_nesting_depth_match: u32::MAX,
        ..base
    };
    refused(
        "nested, 4 x 10^9 deep",
        &parens(Extent::Search, u32::MAX),
        unlimited,
        "SFX-LIM-004",
    );
    let checked = accepted("nested at the limit", &parens(Extent::WholeText, max), base);
    let d = max as usize;
    let group = format!("{}{}", "(".repeat(d - 1), ")".repeat(d - 1));
    let text = format!("({})", group.repeat((MIB - 2) / group.len()));
    let answer = is_match("1 MiB at full depth", run_bound(&base), &checked, &text);
    assert_eq!(answer, Ok(true));
    let deep = format!("{}{}", "(".repeat(d + 1), ")".repeat(d + 1));
    assert_eq!(
        is_match("one level too deep", run_bound(&base), &checked, &deep),
        Ok(false)
    );
    let checked = accepted("nested search", &parens(Extent::Search, max), base);
    let text = "(".repeat(MIB);
    for (name, result) in [
        (
            "1 MiB of opens",
            find("1 MiB of opens", run_bound(&base), &checked, &text).map(drop),
        ),
        (
            "find_all, 1 MiB of opens",
            find_all(
                "find_all, 1 MiB of opens",
                run_bound(&base),
                &checked,
                &text,
            )
            .map(drop),
        ),
    ] {
        // Either the whole text is searched in budget or the meter says why.
        if let Err(e) = result {
            assert!(
                matches!(e, MatchError::LimitExceeded { .. }),
                "{name}: {e:?}"
            );
        }
    }
    let text = "()".repeat(100_000);
    let (all, _) = find_all("10^5 groups", run_bound(&base), &checked, &text).unwrap();
    assert_eq!(all.len(), 100_000);
}

// --- Input generation (M3b) ---------------------------------------------------
//
// The generators get the same watches: a 64 KiB stack (they must not recurse
// over depth), a memory bound, a time ceiling, and typed errors.

/// Every choice the first: no randomness is needed to attack.
struct First;

impl Rng for First {
    fn below(&mut self, _: u64) -> u64 {
        0
    }
}

/// What one generation call may hold: the compiled pattern twice over (the
/// tree is kept), its results, and `compare`'s states.
fn generation_bound(limits: &Limits, budget: &GenerationLimits, nodes: usize) -> usize {
    compile_bound(limits, 2 * nodes, limits.max_instructions as usize)
        + run_bound(limits)
        + budget.max_state_bytes as usize
        + 64 * MIB
}

fn outcome<T>(result: &Result<T, GenerateError>) -> String {
    match result {
        Ok(_) => "ok".into(),
        Err(e) => format!("{e}"),
    }
}

/// Examples, near misses and a worst case, each a result or a typed error.
fn generate_all(name: &str, pattern: &Pattern, limits: Limits, budget: GenerationLimits) {
    let bound = generation_bound(&limits, &budget, pattern.nodes.len());
    case(name, bound, || {
        let generator = match Generator::new(pattern, limits, budget) {
            Ok(generator) => generator,
            Err(e) => return (e.id.as_str().to_owned(), ()),
        };
        let examples = generator.examples(&mut First);
        let mut said = format!("examples {}", outcome(&examples));
        if let Ok(examples) = &examples {
            assert!(examples.examples.len() <= budget.max_results);
            for e in &examples.examples {
                assert!(e.text.len() <= budget.max_text_bytes);
            }
            let misses = generator.near_misses(examples);
            said += &format!(
                " ({}), misses {}",
                examples.examples.len(),
                outcome(&misses)
            );
            if let Ok(misses) = &misses {
                said += &format!(" ({})", misses.misses.len());
            }
        }
        let worst = generator.worst_case(100_000, Work::Find);
        said += &format!(", worst {}", outcome(&worst));
        if let Ok(worst) = worst {
            assert!(worst.text.len() <= budget.max_text_bytes);
            assert!(Some(worst.steps) <= worst.bound, "{name}: over the bound");
        }
        (said, ())
    });
}

#[test]
fn generation_on_huge_and_deep_patterns_stays_within_budget() {
    let budget = GenerationLimits::default();
    // Ten thousand levels, each a choice between going deeper and stopping.
    let deep = Limits {
        max_nesting_depth: 25_000,
        max_ast_nodes: 50_000,
        ..wide()
    };
    let mut ir = Ir::new();
    let mut node = ir.literal("z");
    for _ in 0..10_000 {
        let a = ir.literal("a");
        let inner = ir.seq(&[a, node]);
        let stop = ir.literal("b");
        node = ir.choice(&[stop, inner]);
    }
    let mut pattern = ir.finish(node, Extent::WholeText);
    // The ambiguity check runs out of budget at this depth, which would leave
    // generation untried.
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    generate_all("generate: 10,000 levels", &pattern, deep, budget);

    // 5,000 keywords.
    let mut ir = Ir::new();
    let branches: Vec<NodeId> = (0..5_000).map(|i| ir.literal(&word(i))).collect();
    let root = ir.choice(&branches);
    let pattern = ir.finish(root, Extent::Search);
    generate_all("generate: 5,000 keywords", &pattern, wide(), budget);

    // Loop counts far past the text cap.
    let pattern = repeated(&[(50_000, Some(50_000))], "a");
    generate_all("generate: a{50000}", &pattern, wide(), budget);
    let pattern = repeated(&[(100, Some(100)), (100, Some(100))], "a");
    generate_all("generate: (a{100}){100}", &pattern, wide(), budget);
    let pattern = repeated(&[(0, Some(100_000))], "");
    generate_all("generate: empty{0,100000}", &pattern, wide(), budget);

    // Copies of a capture: the text doubles with each.
    let mut ir = Ir::new();
    let a = ir.literal("abcdefgh");
    let x = ir.capture("x", a);
    let mut steps = vec![x];
    steps.extend((0..2_000).map(|_| ir.same_text("x")));
    let root = ir.seq(&steps);
    let pattern = ir.finish(root, Extent::WholeText);
    generate_all("generate: 2,000 copies", &pattern, wide(), budget);

    // Tiny budgets: each call ends in a typed error.
    for (name, budget) in [
        (
            "work",
            GenerationLimits {
                max_work: 0,
                ..budget
            },
        ),
        (
            "candidates",
            GenerationLimits {
                max_candidates: 0,
                ..budget
            },
        ),
        (
            "steps",
            GenerationLimits {
                max_vm_steps: 0,
                ..budget
            },
        ),
    ] {
        let pattern = repeated(&[(1, Some(3))], "a");
        let generator = Generator::new(&pattern, Limits::default(), budget).unwrap();
        for said in [
            outcome(&generator.examples(&mut First)),
            outcome(&generator.worst_case(10, Work::Find)),
        ] {
            println!("HOSTILE | generate: no {name} | {said}");
            // A worst case judges no candidate.
            assert!(
                said.contains("budget") || name == "candidates",
                "{name}: {said}"
            );
        }
    }
}

/// The `i`th of a list of distinct words.
fn word(i: u64) -> String {
    let mut x = i.wrapping_mul(0x9E37_79B9) % 308_915_776; // 26^6
    let mut word = String::from("k");
    for _ in 0..6 {
        word.push(char::from(b'a' + (x % 26) as u8));
        x /= 26;
    }
    word
}

fn keyword_list(words: &[String], extent: Extent, limits: Limits) -> CheckedPattern {
    let mut ir = Ir::new();
    let branches: Vec<NodeId> = words.iter().map(|w| ir.literal(w)).collect();
    let root = ir.choice(&branches);
    CheckedPattern::compile(&ir.finish(root, extent), limits).expect("a plain list")
}

#[test]
fn compare_on_two_lists_of_five_thousand_words_finishes() {
    let words: Vec<String> = (0..5_000).map(word).collect();
    let mut reversed = words.clone();
    reversed.reverse();
    let mut changed = words.clone();
    changed[4_321] = "kzzzzz".to_owned();
    let budget = GenerationLimits::default();
    for extent in [Extent::WholeText, Extent::Search] {
        let limits = wide();
        let bound = 2 * generation_bound(&limits, &budget, 5_001);
        case(&format!("compare 5,000 words, {extent:?}"), bound, || {
            let first = keyword_list(&words, extent, limits);
            let same = compare(&first, &keyword_list(&reversed, extent, limits), &budget)
                .expect("within the default budgets");
            assert!(same.is_equivalent(), "{same:?}");
            let other = compare(&first, &keyword_list(&changed, extent, limits), &budget)
                .expect("within the default budgets");
            assert_eq!(other.only_first.as_deref(), Some(words[4_321].as_str()));
            assert_eq!(other.only_second.as_deref(), Some("kzzzzz"));
            (format!("equivalent, then {other:?}"), ())
        });
    }
}

#[test]
fn compare_that_cannot_finish_says_how_far_it_got() {
    // "a, then forty more" from anywhere: a state for every subset.
    let blowup = |n: u32| {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let any = ir.set(&[('a', 'b')]);
        let tail = ir.repeat(any, n, Some(n));
        let end = ir.position(PositionKind::EndOfText);
        let root = ir.seq(&[a, tail, end]);
        let pattern = reporting(ir.finish(root, Extent::Search));
        CheckedPattern::compile(&pattern, Limits::default()).expect("valid")
    };
    let budget = GenerationLimits::default();
    let limits = Limits::default();
    let bound = 2 * generation_bound(&limits, &budget, 16);
    case("compare: exponential states", bound, || {
        let result = compare(&blowup(40), &blowup(40), &budget);
        let said = outcome(&result);
        match result {
            Err(GenerateError::Budget { decided_length, .. }) => {
                let decided = decided_length.expect("how far");
                assert!(decided > 5);
                (format!("{said}, decided to {decided}"), ())
            }
            other => panic!("{other:?}"),
        }
    });
    // Equality has no finite state: every text is tried until the budget ends.
    let same = |low: char| {
        let mut ir = Ir::new();
        let letter = ir.set(&[(low, 'z')]);
        let x = ir.capture("x", letter);
        let again = ir.same_text("x");
        let root = ir.seq(&[x, again]);
        CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default()).unwrap()
    };
    let budget = GenerationLimits {
        max_work: 300_000,
        ..budget
    };
    case("compare: enumeration", bound, || {
        let result = compare(&same('a'), &same('a'), &budget);
        let said = outcome(&result);
        assert!(matches!(
            result,
            Err(GenerateError::Budget {
                decided_length: Some(_),
                ..
            })
        ));
        (said, ())
    });
}

/// 4,500 sets, each inside the one before: nine thousand classes of
/// character, each named by up to 4,500 sets.
#[test]
fn compare_over_nested_sets_keeps_its_memory_small() {
    const SETS: u32 = 4_500;
    let mut ir = Ir::new();
    let sets: Vec<NodeId> = (0..SETS)
        .map(|i| ir.set(&[(char_at(0x100 + i), char_at(0x100 + 2 * SETS - i))]))
        .collect();
    let root = ir.seq(&sets);
    let pattern = ir.finish(root, Extent::WholeText);
    let checked = accepted("nested sets", &pattern, wide());
    let budget = GenerationLimits::default();
    let bound = 24 * KIB * KIB;
    case("compare 4,500 nested sets", bound, || {
        let found = compare(&checked, &checked, &budget);
        (format!("{found:?}"), ())
    });
    // With work to spare, so that every class is built.
    let more = GenerationLimits {
        max_work: 200_000_000,
        ..budget
    };
    case("compare 4,500 nested sets, more work", bound, || {
        let found = compare(&checked, &checked, &more);
        (format!("{found:?}"), ())
    });
}

fn char_at(value: u32) -> char {
    char::from_u32(value).expect("below the surrogates")
}

/// The bytes `f` allocates on this thread, whether or not it keeps them.
fn allocated<T>(f: impl FnOnce() -> T) -> (usize, T) {
    let before = TOTAL.with(Cell::get);
    let value = f();
    (TOTAL.with(Cell::get) - before, value)
}

/// `n` windows that always need testing, then a set of 60,000 ranges that no
/// window has any use for.
#[test]
fn examples_over_many_windows_cost_in_proportion_to_their_number() {
    let cost = |n: u32| {
        let mut ir = Ir::new();
        let mut steps: Vec<NodeId> = (0..n)
            .map(|_| {
                let a = ir.literal("a");
                ir.context(true, false, a)
            })
            .collect();
        steps.insert(0, ir.literal("a"));
        let ranges: Vec<(char, char)> = (0..60_000)
            .map(|i| (char_at(0x1_0000 + 2 * i), char_at(0x1_0000 + 2 * i)))
            .collect();
        let set = ir.set(&ranges);
        steps.push(ir.repeat(set, 0, Some(1)));
        let root = ir.seq(&steps);
        let mut pattern = ir.finish(root, Extent::Search);
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        let generator = Generator::new(&pattern, wide(), GenerationLimits::default())
            .unwrap_or_else(|e| panic!("{n} windows: {e}"));
        let name = format!("examples over {n} windows");
        case(&name, 256 * MIB, || {
            let (bytes, found) = allocated(|| generator.examples(&mut First));
            let found = found.map(|f| f.examples.len());
            (format!("{found:?}, {} KiB allocated", bytes / KIB), bytes)
        })
    };
    let (small, middle) = (cost(1_000), cost(4_000));
    cost(8_000);
    // Four times the windows: linear work allocates about four times as much,
    // a copy of the pattern per window about eight.
    assert!(middle <= 5 * small, "{small} then {middle}");
}

/// A stop longer than any text the generator may write is never pasted onto
/// one only to be thrown away.
#[test]
fn a_pad_over_the_text_cap_is_not_built() {
    const STOP: usize = 100_000;
    let mut ir = Ir::new();
    let branches: Vec<NodeId> = ["a", "b", "c", "d", "e", "f", "g", "h"]
        .into_iter()
        .map(|s| ir.literal(s))
        .collect();
    let either = ir.choice(&branches);
    let scan = ir.scan_up_to(&[&"z".repeat(STOP)], false);
    let root = ir.seq(&[either, scan]);
    let mut pattern = ir.finish(root, Extent::Search);
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    let generator = Generator::new(&pattern, wide(), GenerationLimits::default()).unwrap();
    case("examples beside a 100,000 letter stop", 256 * MIB, || {
        let (bytes, found) = allocated(|| generator.examples(&mut First));
        let found = found.map(|f| f.examples.len());
        // The stop is copied once, into the list of pads.
        assert!(bytes < 4 * STOP, "{bytes} bytes allocated");
        (format!("{found:?}, {} KiB allocated", bytes / KIB), ())
    });
}

/// Work per line must not grow with the program unless it is charged: two
/// thousand stops in the pattern, four hundred thousand lines that each cost
/// two units.
#[test]
fn many_stops_and_many_empty_lines() {
    let mut ir = Ir::new();
    let mut steps: Vec<NodeId> = (0..2_000).map(|_| ir.scan_up_to(&["x"], false)).collect();
    steps.push(ir.literal("x"));
    let root = ir.seq(&steps);
    let mut pattern = ir.finish(root, Extent::EachLine(LineFamily::Safex));
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    let limits = Limits {
        max_vm_workspace_bytes: 1 << 30,
        ..wide()
    };
    let checked = accepted("2,000 stops", &pattern, limits);
    let text = "\n".repeat(400_000);
    let found = is_match(
        "400,000 empty lines under 2,000 stops",
        run_bound(&limits),
        &checked,
        &text,
    );
    assert_eq!(found, Ok(false));
}

// --- Allocations no budget sees ------------------------------------------------

/// A repetition of nothing lowers to nothing, so lowering must not list its
/// rounds: at 2^28 rounds that list alone was over 12 GB. The smaller size
/// runs first, so a regression fails there instead of exhausting memory.
#[test]
fn repeating_nothing_lists_no_rounds() {
    for n in [1_u32 << 20, 1 << 28] {
        for (name, min, max) in [
            ("{n,n}", n, Some(n)),
            ("{n,}", n, None),
            ("{n,n+3}", n, Some(n + 3)),
        ] {
            let empty = pattern(Extent::Search, |ir| {
                let nothing = ir.seq(&[]);
                ir.repeat(nothing, min, max)
            });
            let limits = Limits {
                max_repeat: n + 3,
                // Two steps a round, and a little for the nodes.
                max_compile_steps: 2 * u64::from(n) + 16,
                ..Limits::default()
            };
            let name = format!("nothing{name}, n = {n}");
            case(&name, MIB, || {
                let result = CheckedPattern::compile(&empty, limits);
                assert!(result.is_ok(), "{}", show_compile(&result));
                (show_compile(&result), ())
            });
        }
    }
}

/// `worst_case` builds a text of the length asked for. It must charge the
/// work for it first: with a long length and the default work budget the
/// answer is a refusal, with next to nothing allocated. Both ways of
/// stretching a text: repeating the tree's derivation, and repeating the tail
/// of a grown text where the derivation is empty.
#[test]
fn worst_case_charges_for_a_text_before_building_it() {
    // Both past the default `max_work`. The smaller runs first, so a
    // regression fails there instead of allocating gigabytes.
    for length in [1_usize << 25, 1 << 31] {
        for min in [1, 0] {
            let a = pattern(Extent::Search, |ir| {
                let a = ir.literal("a");
                ir.repeat(a, min, None)
            });
            let limits = Limits {
                max_input_bytes: length,
                ..Limits::default()
            };
            let budget = GenerationLimits {
                max_text_bytes: length,
                ..GenerationLimits::default()
            };
            let generator = Generator::new(&reporting(a), limits, budget).expect("compiles");
            let name = format!("worst_case of \"a\"{{{min},}}, {length} bytes");
            case(&name, 4 * MIB, || {
                let result = generator.worst_case(length, Work::Find);
                let refused = matches!(
                    result,
                    Err(GenerateError::Budget {
                        resource: GenerateResource::Work,
                        ..
                    })
                );
                assert!(refused, "{result:?}");
                ("Work budget".to_string(), ())
            });
        }
    }
}

/// The stops of `text up to` are refused before anything is copied from them.
/// The price of the table needs the count of characters and of different
/// characters; taking those by collecting every character once copied 1.1 GiB
/// from a 300 MB stop, only to refuse it (the seventh review's F2).
#[test]
fn oversized_stops_are_refused_without_copying_them() {
    // Longer than `max_compile_steps` in one repeated letter, and shorter
    // than it in letters that are all different.
    let long = "a".repeat(4_000_000);
    let distinct: String = ('\u{10000}'..).take(200_000).collect();
    let many = vec!["ab"; 200_000];
    for (name, stops) in [
        ("one long stop", vec![long.as_str()]),
        ("a long stop after a short one", vec!["-->", long.as_str()]),
        ("many different characters", vec![distinct.as_str()]),
        ("many short stops", many),
    ] {
        let p = pattern(Extent::Search, |ir| ir.scan_up_to(&stops, false));
        let before = TOTAL.with(Cell::get);
        let result = CheckedPattern::compile(&p, Limits::default());
        let allocated = TOTAL.with(Cell::get) - before;
        println!(
            "STOPS | {name} | {} | {allocated} bytes",
            show_compile(&result)
        );
        assert_eq!(result.expect_err(name).id.as_str(), "SFX-LIM-004", "{name}");
        assert!(allocated <= BASE, "{name}: allocated {allocated} bytes");
    }
}

/// The start skip reads the text before charging for it, so it may read no
/// further than the budget pays. A search refused after ten steps must not get
/// slower as the text gets longer: otherwise every refused call would read the
/// whole text for free, and many of them would be quadratic.
#[test]
fn a_refused_search_does_not_read_the_rest_of_the_text() {
    let p = pattern(Extent::Search, |ir| ir.literal("b"));
    let limits = Limits {
        max_match_steps: 10,
        ..Limits::default()
    };
    let checked = accepted("skip past a budget", &p, limits);
    assert!(checked.has_start_skip());
    let refusals = |text: &str| {
        let start = Instant::now();
        for _ in 0..1_000 {
            assert_eq!(resource(checked.find(text)), "MatchSteps");
        }
        start.elapsed()
    };
    let short = refusals(&"a".repeat(100));
    let long = refusals(&"a".repeat(1 << 20));
    println!("SKIP | refused searches | 100 bytes {short:?} | 1 MiB {long:?}");
    assert!(
        long <= short * 20 + Duration::from_millis(500),
        "{long:?} on 1 MiB, {short:?} on 100 bytes"
    );
}

/// Scans honestly and records how much each call was offered and given.
#[derive(Debug)]
struct Offered(Mutex<Vec<(usize, usize, usize)>>);

impl StartScan for Offered {
    fn scan(&self, hay: &[u8], from: usize, max_bytes: usize, set: &LeadSet) -> Scanned {
        self.0.lock().unwrap().push((hay.len(), from, max_bytes));
        SafeScan.scan(hay, from, max_bytes, set)
    }
}

static OFFERED: Offered = Offered(Mutex::new(Vec::new()));

/// The same property without a clock, which is what can fail: a full scan of
/// 1 MiB is quick enough to hide inside the time above. Under ten steps no
/// scanner is offered, or handed, more than the ten bytes they pay for. The
/// skips that break this are the negative controls in `src/skip_tests.rs`.
#[test]
fn a_refused_search_hands_its_scanner_no_more_than_it_pays_for() {
    let p = pattern(Extent::Search, |ir| ir.literal("b"));
    let limits = Limits {
        max_match_steps: 10,
        ..Limits::default()
    };
    let text = "a".repeat(1 << 20);
    let compile = || accepted("scan within the budget", &p, limits);
    for checked in [
        compile().with_start_scan(&OFFERED),
        compile().with_trusted_start_scan(&OFFERED),
    ] {
        OFFERED.0.lock().unwrap().clear();
        assert_eq!(resource(checked.find(&text)), "MatchSteps");
        let calls = std::mem::take(&mut *OFFERED.0.lock().unwrap());
        assert!(!calls.is_empty(), "the scanner is asked");
        for (length, from, max_bytes) in calls {
            assert!(
                from == 0 && max_bytes <= 10 && length <= 10,
                "{length} bytes from {from}, at most {max_bytes}"
            );
        }
    }
}
