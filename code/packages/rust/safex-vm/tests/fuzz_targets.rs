//! # Fuzz targets on the repository's own engine (VER06)
//!
//! Five targets, each a way of reading the fuzzer's bytes:
//!
//! | Target | The bytes become | It fails if |
//! |---|---|---|
//! | `ir_bytes` | an IR arena, built with as little care as possible | anything panics, or the compiler blames itself |
//! | `smith_ops` | a valid pattern, mutated | an operation panics, `split` and `find_all` disagree, or a refusal is of an unexpected kind |
//! | `differential` | a small pattern and text | the VM or the ambiguity check disagrees with the oracle |
//! | `generate` | two patterns | generation panics or reports a text the oracle contradicts |
//! | `budgets` | a pattern, a text and one budget set below what the run used | the breach is not that budget's typed error, or a budget equal to the need changes the answer |
//!
//! `budgets` measures a run's need where the VM reports it. A compile budget
//! reports none, so the target searches for the smallest limit that compiles:
//! one less must be that budget's diagnostic. A search cannot see a check
//! that is not made at all, so two facts are also known in advance: an
//! ambiguous pattern is never accepted, however small the ambiguity budget,
//! and a subtree under `{0,0}` is priced although nothing of it is written.
//!
//! ## The coverage signal
//!
//! `coding_adventures_test_bootstrap::fuzz` has no compiler instrumentation: a
//! target says which "edges" it saw (VER06 §9.4 #10). Here an edge is a hash
//! of one of:
//!
//! - an IR node kind with its parent's kind, and whether the pattern compiled;
//! - a diagnostic, an extent, a match policy, an analysis;
//! - an instruction of the lowered program: its opcode and what it did (ran,
//!   waited, passed, failed), alone, after the previous opcode, and by program
//!   counter (the first 64). This comes from `CheckedPattern::visited`, which
//!   only the `trace` feature has. **Without it these edges are missing**: the
//!   same targets run with the same assertions, but the search is steered by
//!   the first two kinds alone, so it keeps fewer inputs and reaches less of
//!   the VM. There is no stand-in signal.
//!
//! It is far coarser than instrumented edge coverage: two paths through the
//! validator that end in the same diagnostic look alike.
//!
//! ## Running
//!
//! The bounded campaigns run with the other tests, with `--features trace`
//! or without it. The long ones are ignored (and should have the feature):
//!
//! ```text
//! SAFEX_FUZZ_ITERATIONS=1000000 cargo test --release -p safex-vm --features trace \
//!     --config profile.release.overflow-checks=true \
//!     --config profile.release.debug-assertions=true \
//!     --test fuzz_targets -- --ignored --nocapture --test-threads=1 long_
//! ```
//!
//! The two `--config` flags matter: a release build otherwise wraps on
//! overflow and compiles out the crate's `debug_assert!`s, so a campaign
//! would not see either.
//!
//! A failing input is written under the target directory and reported as a
//! TAP line holding only the target, the kind and a signature.
//!
//! Not caught: a hang (an execution is only timed after it ends), running out
//! of memory, and memory errors (the crate forbids `unsafe`).

#[allow(dead_code)]
#[path = "support/oracle.rs"]
mod oracle;
#[allow(dead_code)]
#[path = "support/smith.rs"]
mod smith;

use coding_adventures_test_bootstrap::fuzz::{
    self, format_tap_failure, CoverageBitmap, FuzzOptions, FuzzOutcome, FuzzReport, FID_FUZZ_CRASH,
    FID_FUZZ_PANIC,
};
use coding_adventures_test_bootstrap::prng::fnv1a64;
use oracle::{all_matches, conflict, Policy};
use safex_vm::generate::{
    compare, Coverage, GenerateError, GenerationLimits, Generator, Rng, Work,
};
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, LineFamily, MatchPolicy, NotInM1, PositionKind, ValueModifier,
};
use safex_vm::{
    CheckedPattern, Extent, Ir, Limits, Match, MatchError, MatchResource, NodeId, NodeKind,
    Operation, Pattern, TemplatePart, Usage,
};
use smith::{feature, Choices, Config, Tree, MUTATIONS};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

// --- What a target reports ----------------------------------------------------

/// The edges one execution saw.
#[derive(Default)]
struct Edges(Vec<usize>);

impl Edges {
    fn add(&mut self, parts: &[&str], number: u64) {
        let mut key = Vec::with_capacity(64);
        for part in parts {
            key.extend_from_slice(part.as_bytes());
            key.push(0);
        }
        key.extend_from_slice(&number.to_le_bytes());
        self.0.push(fnv1a64(&key) as usize);
    }

    /// The node kinds the validator is about to walk.
    fn tree(&mut self, pattern: &Pattern, compiled: bool) {
        for node in &pattern.nodes {
            let parent = kind(&node.kind);
            self.add(&["node", parent], u64::from(compiled));
            for child in children(&node.kind) {
                if let Some(child) = pattern.nodes.get(child.0) {
                    self.add(&["under", parent, kind(&child.kind)], u64::from(compiled));
                }
            }
        }
    }

    /// What the program did on `text`. Without the `trace` feature the
    /// library does not record it, so nothing is added.
    #[cfg(not(feature = "trace"))]
    fn run(&mut self, _: &CheckedPattern, _: &str) {}

    /// What the program did on `text`.
    #[cfg(feature = "trace")]
    fn run(&mut self, checked: &CheckedPattern, text: &str) {
        let mut before = "";
        for (pc, (opcode, did)) in checked.visited(text).into_iter().enumerate() {
            let did = u64::from(did);
            self.add(&["did", opcode], did);
            self.add(&["after", before, opcode], did);
            self.add(&["at", opcode], (pc.min(63) as u64) << 4 | did);
            before = opcode;
        }
    }

    fn compiled(&mut self, pattern: &Pattern, result: &Compiled) {
        self.tree(pattern, result.is_ok());
        let policy = format!("{:?}{:?}", pattern.extent, pattern.policies.match_policy);
        match result {
            Ok(checked) => {
                let analysis = format!("{:?}", checked.ambiguity_analysis());
                let analysis = analysis.split(['(', ' ']).next().unwrap_or("");
                self.add(&["ok", &policy, analysis], 0);
            }
            Err(e) => self.add(&["refused", &policy, e.id.as_str()], 0),
        }
    }
}

type Compiled = Result<CheckedPattern, safex_vm::CompileError>;

fn kind(node: &NodeKind) -> &'static str {
    match node {
        NodeKind::Literal { .. } => "Literal",
        NodeKind::Set { .. } => "Set",
        NodeKind::Seq(_) => "Seq",
        NodeKind::Choice(_) => "Choice",
        NodeKind::Repeat { max: None, .. } => "Loop",
        NodeKind::Repeat { .. } => "Repeat",
        NodeKind::Capture { .. } => "Capture",
        NodeKind::Position(_) => "Position",
        NodeKind::ScanUpTo { .. } => "ScanUpTo",
        NodeKind::SameText { .. } => "SameText",
        NodeKind::Context { .. } => "Context",
        NodeKind::Nested { .. } => "Nested",
        NodeKind::Intersect(_) => "Intersect",
        NodeKind::Except { .. } => "Except",
        NodeKind::NotInM1(_) => "NotInM1",
    }
}

fn children(node: &NodeKind) -> &[NodeId] {
    match node {
        NodeKind::Seq(c) | NodeKind::Choice(c) | NodeKind::Intersect(c) => c,
        NodeKind::Repeat { child, .. }
        | NodeKind::Capture { child, .. }
        | NodeKind::Context { child, .. }
        | NodeKind::Nested { content: child, .. } => std::slice::from_ref(child),
        _ => &[],
    }
}

/// A target: `Err` is an oracle's complaint, named; a panic is caught.
type Target = fn(&[u8], &mut Edges) -> Result<(), &'static str>;

fn ensure(holds: bool, complaint: &'static str) -> Result<(), &'static str> {
    holds.then_some(()).ok_or(complaint)
}

// --- The bytes as decisions -----------------------------------------------------

/// The bytes, read from the front. Exhausted input answers zero, so every
/// generator built on it terminates.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn byte(&mut self) -> u8 {
        let Some((&first, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        first
    }

    /// A number in `0..n`.
    fn pick(&mut self, n: u64) -> u64 {
        if n <= 1 {
            return 0;
        }
        let mut value = u64::from(self.byte());
        if n > 256 {
            value = value << 8 | u64::from(self.byte());
        }
        value % n
    }
}

impl Choices for Bytes<'_> {
    fn below(&mut self, n: u64) -> u64 {
        self.pick(n)
    }
}

impl Rng for Bytes<'_> {
    fn below(&mut self, n: u64) -> u64 {
        self.pick(n)
    }
}

/// Small budgets: the fuzzer should spend its time on shapes, not sizes.
fn limits() -> Limits {
    Limits {
        max_ast_nodes: 512,
        max_repeat: 1_000,
        max_compile_steps: 20_000,
        max_instructions: 2_000,
        max_ambiguity_check_steps: 100_000,
        max_ambiguity_check_bytes: 4 << 20,
        max_input_bytes: 4_096,
        max_match_steps: 500_000,
        max_iteration_steps: 500_000,
        max_vm_workspace_bytes: 4 << 20,
        max_matches: 1_000,
        max_output_bytes: 8_192,
        max_result_bytes: 1 << 20,
        max_template_parts: 64,
        ..Limits::default()
    }
}

/// Run every operation; each may fail with a typed error, none may panic.
/// What does succeed must hang together.
fn operations(checked: &CheckedPattern, text: &str) -> Result<(), &'static str> {
    let _ = checked.is_match(text);
    let _ = checked.find(text);
    let all = checked.find_all(text);
    let pieces = checked.split(text);
    let template: Vec<TemplatePart> = checked
        .capture_names()
        .iter()
        .take(8)
        .cloned()
        .map(TemplatePart::Capture)
        .chain([TemplatePart::Literal("$1".into())])
        .collect();
    let _ = checked.replace(text, &template);
    if let (Ok(all), Ok(pieces)) = (all, pieces) {
        ensure(pieces.len() == all.len() + 1, "split-count")?;
        let mut rebuilt = pieces[0].to_string();
        for (found, piece) in all.iter().zip(&pieces[1..]) {
            rebuilt.push_str(&text[found.span.clone()]);
            rebuilt.push_str(piece);
        }
        ensure(rebuilt == text, "split-does-not-rebuild")?;
    }
    Ok(())
}

// --- ir_bytes -----------------------------------------------------------------

/// Mostly an unused earlier node (so that trees happen), sometimes anything.
fn child(b: &mut Bytes, free: &mut Vec<usize>, count: usize) -> NodeId {
    let roll = b.byte();
    if roll < 240 && !free.is_empty() {
        return NodeId(free.swap_remove(usize::from(roll) % free.len()));
    }
    NodeId(match roll {
        255 => usize::MAX,
        _ => usize::from(b.byte()) % (count + 2),
    })
}

fn scalar(b: &mut Bytes) -> u32 {
    match b.byte() {
        0 => 0xD7FF,
        1 => 0xD800,
        2 => 0xE000,
        3 => 0x10_FFFF,
        4 => 0x11_0000,
        5 => u32::MAX,
        6 => 10,
        7 => 13,
        n => u32::from(b'a' + n % 6),
    }
}

fn letters(b: &mut Bytes, longest: u64) -> String {
    const LETTERS: [char; 10] = [
        'a',
        'b',
        'c',
        '\n',
        '\r',
        '\u{301}',
        '\u{10FFFF}',
        '.',
        '0',
        '_',
    ];
    let length = b.pick(longest + 1);
    (0..length).map(|_| LETTERS[b.pick(10) as usize]).collect()
}

fn line(b: &mut Bytes) -> LineFamily {
    if b.byte() < 250 {
        LineFamily::Safex
    } else {
        LineFamily::Lf
    }
}

fn arbitrary_node(b: &mut Bytes, free: &mut Vec<usize>, index: usize) -> NodeKind {
    match b.pick(16) {
        0..=2 => NodeKind::Literal {
            text: letters(b, 4),
            case: if b.byte() < 250 {
                CaseMode::Exact
            } else {
                CaseMode::AsciiFold
            },
        },
        3..=4 => {
            let n = b.pick(4);
            NodeKind::Set {
                ranges: (0..n).map(|_| (scalar(b), scalar(b))).collect(),
            }
        }
        5..=6 => {
            let n = b.pick(4);
            NodeKind::Seq((0..n).map(|_| child(b, free, index)).collect())
        }
        7..=8 => {
            let n = b.pick(4);
            NodeKind::Choice((0..n).map(|_| child(b, free, index)).collect())
        }
        9..=11 => {
            let min = match b.byte() {
                255 => u32::MAX,
                n => u32::from(n % 5),
            };
            let max = match b.byte() {
                0..=80 => None,
                255 => Some(u32::MAX),
                n => Some(min.saturating_add(u32::from(n % 6)).saturating_sub(1)),
            };
            NodeKind::Repeat {
                child: child(b, free, index),
                min,
                max,
                lazy: b.byte() == 255,
            }
        }
        12..=13 => {
            let name = match b.byte() {
                0 => Vec::new(),
                1 => vec![String::new()],
                2 => vec![letters(b, 3)],
                3 => vec!["x".into()],
                n => vec![format!("c{index}"), format!("s{}", n % 3)],
            };
            NodeKind::Capture {
                name,
                child: child(b, free, index),
                modifier: ValueModifier::Raw,
            }
        }
        14 if b.byte() < 64 => NodeKind::Context {
            behind: b.byte() < 128,
            negated: b.byte() < 128,
            child: child(b, free, index),
        },
        14 => NodeKind::Position(match b.pick(7) {
            0 => PositionKind::StartOfText,
            1 => PositionKind::EndOfText,
            2 => PositionKind::StartOfLine(line(b)),
            3 => PositionKind::EndOfLine(line(b)),
            4 => PositionKind::WordBoundary,
            5 => PositionKind::NotWordBoundary,
            _ => PositionKind::EndBeforeFinalNewline(line(b)),
        }),
        _ => match b.byte() {
            0..=119 => NodeKind::Seq(Vec::new()),
            120..=249 => {
                let n = b.pick(4);
                NodeKind::ScanUpTo {
                    stops: (0..n).map(|_| letters(b, 4)).collect(),
                    include: b.byte() < 128,
                }
            }
            250..=252 => NodeKind::SameText {
                name: match b.byte() {
                    0..=200 => vec![format!("c{}", b.pick(index as u64 + 1)), "s0".into()],
                    _ => vec!["x".into()],
                },
            },
            253..=254 => NodeKind::Nested {
                open: letters(b, 2),
                close: letters(b, 2),
                depth: match b.byte() {
                    255 => u32::MAX,
                    n => u32::from(n % 6),
                },
                content: child(b, free, index),
            },
            _ => NodeKind::NotInM1(NotInM1::Empty),
        },
    }
}

fn ir_bytes(data: &[u8], edges: &mut Edges) -> Result<(), &'static str> {
    let mut b = Bytes(data);
    let extent = match b.pick(4) {
        0 => Extent::WholeText,
        1 => Extent::AtStart,
        2 => Extent::Search,
        _ => Extent::EachLine(line(&mut b)),
    };
    let report = b.byte() < 64;
    let text = letters(&mut b, 24);

    let mut ir = Ir::new();
    let mut free: Vec<usize> = Vec::new();
    let count = 1 + b.pick(40) as usize;
    for index in 0..count {
        let kind = arbitrary_node(&mut b, &mut free, index);
        free.push(ir.add(kind).0);
    }
    // Usually join what is left over, so the whole arena is one tree.
    let root = if b.byte() < 240 {
        if free.len() > 1 {
            let rest: Vec<NodeId> = free.drain(..).map(NodeId).collect();
            ir.seq(&rest)
        } else {
            NodeId(free[0])
        }
    } else {
        NodeId(b.pick(64) as usize)
    };
    let mut pattern = ir.finish(root, extent);
    if report {
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    if b.byte() < 64 {
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    }
    if b.byte() == 255 {
        pattern.ir_version = u32::from(b.byte());
    }
    let result = CheckedPattern::compile(&pattern, limits());
    edges.compiled(&pattern, &result);
    match result {
        Ok(checked) => {
            edges.run(&checked, &text);
            operations(&checked, &text)
        }
        // A compiler bug, never the input's fault.
        Err(e) => ensure(e.id.as_str() != "SFX-INT-001", "compiler-invariant"),
    }
}

// --- smith_ops ------------------------------------------------------------------

fn smith_ops(data: &[u8], edges: &mut Edges) -> Result<(), &'static str> {
    let mut c = Bytes(data);
    let mut config = Config {
        depth: 2 + c.pick(5) as u32,
        width: 2 + c.pick(3),
        bound: 2 + c.pick(30),
        ..Config::default()
    };
    if c.pick(2) == 0 {
        config = config.swarm(&mut c);
    }
    // Comparisons and balanced delimiters, half the time.
    if c.pick(2) == 0 {
        config.features |= feature::EQUAL | feature::NESTED;
    }
    let extent = smith::extent(&mut c);
    let report = c.pick(4) == 0;
    let text = smith::text(
        &mut c,
        &Config {
            features: config.features | Config::default().features,
            ..Config::default()
        },
        64,
    );
    let mut tree = smith::tree(&mut c, &config);
    for _ in 0..c.pick(4) {
        if tree.count() < 200 {
            let mutation = MUTATIONS[c.pick(4) as usize];
            smith::mutate(&mut c, &mut tree, mutation);
        }
    }
    if tree.count() > 400 {
        return Ok(());
    }
    let mut pattern = tree.pattern(extent);
    // Captures need `reject`.
    if report && !format!("{tree:?}").contains("Capture") {
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    if c.pick(4) == 0 {
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    let result = CheckedPattern::compile(&pattern, limits());
    edges.compiled(&pattern, &result);
    match result {
        Ok(checked) => {
            edges.run(&checked, &text);
            operations(&checked, &text)
        }
        Err(e) => {
            let id = e.id.as_str();
            ensure(
                id.starts_with("SFX-AMBIG-")
                    || id.starts_with("SFX-LIM-")
                    // What `the same text as` refuses: a search, an unbounded
                    // or ambiguous capture, leftmost-first.
                    || ["SFX-PRIM-003", "SFX-PRIM-005", "SFX-PRIM-006", "SFX-IR-007"].contains(&id),
                "unexpected-refusal",
            )
        }
    }
}

// --- differential -----------------------------------------------------------------

/// A rough upper estimate of how many ways a tree can parse a short text. The
/// oracle keeps every parse, so a repeated choice of repeats makes it (not the
/// crate) exponential.
fn parses(tree: &Tree) -> u64 {
    let each = tree.children().into_iter().map(parses);
    match tree {
        Tree::Seq(_) => each.fold(1, u64::saturating_mul),
        Tree::Choice(_) => each.fold(0, u64::saturating_add),
        Tree::Repeat(child, min, max) => {
            let times = max.unwrap_or(10).max(*min).min(10);
            parses(child).saturating_add(1).saturating_pow(times)
        }
        Tree::Capture(_, child) => parses(child),
        _ => 1,
    }
}

fn differential(data: &[u8], edges: &mut Edges) -> Result<(), &'static str> {
    let mut c = Bytes(data);
    // Small: the oracle lists every parse.
    let mut config = Config::default();
    if c.pick(2) == 0 {
        config = config.swarm(&mut c);
    }
    if c.pick(2) == 0 {
        config.features |= feature::EQUAL | feature::NESTED;
    }
    let extent = smith::extent(&mut c);
    let text = smith::text(
        &mut c,
        &Config {
            features: config.features | Config::default().features,
            ..Config::default()
        },
        10,
    );
    let mut tree = smith::tree(&mut c, &config);
    for _ in 0..c.pick(3) {
        if tree.count() < 40 {
            let mutation = MUTATIONS[c.pick(4) as usize];
            smith::mutate(&mut c, &mut tree, mutation);
        }
    }
    if tree.count() > 60 {
        return Ok(());
    }
    let mut pattern = tree.pattern(extent);
    // Under leftmost-first the oracle's first parse is the rule only where no
    // round of a repetition is empty, so there the run is checked for crashes
    // and budgets; `tests/leftmost_first.rs` compares results with `regex`.
    if c.pick(4) == 0 {
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        let result = CheckedPattern::compile(&pattern, limits());
        edges.compiled(&pattern, &result);
        if let Ok(checked) = result {
            edges.run(&checked, &text);
            let _ = checked.find(&text);
            if checked.allowed_operations().allows(Operation::FindAll) {
                let _ = checked.find_all(&text);
            }
        }
        return Ok(());
    }
    // The crate compiles and runs every case; only the oracle is skipped when
    // it would be the thing that hangs.
    let oracle_can = parses(&tree) <= 2_000;
    let result = CheckedPattern::compile(&pattern, limits());
    edges.compiled(&pattern, &result);
    let checked = match result {
        Ok(checked) => checked,
        Err(e) => {
            return match e.ambiguity.as_ref().filter(|_| oracle_can) {
                Some(found) => ensure(conflict(&pattern, &found.witness), "false-ambiguity"),
                None => {
                    let id = e.id.as_str();
                    ensure(
                        id.starts_with("SFX-LIM-")
                            || id.starts_with("SFX-AMBIG-")
                            || ["SFX-PRIM-003", "SFX-PRIM-005", "SFX-PRIM-006"].contains(&id),
                        "unexpected-refusal",
                    )
                }
            };
        }
    };
    edges.run(&checked, &text);
    let all = checked.allowed_operations().allows(Operation::FindAll);
    let got = if all {
        checked.find_all(&text)
    } else {
        checked.find(&text).map(|m| m.into_iter().collect())
    };
    if !oracle_can {
        return Ok(());
    }
    ensure(!conflict(&pattern, &text), "missed-ambiguity")?;
    // A budget may run out; an answer must be right.
    let Ok(got) = got else { return Ok(()) };
    let mut expected = all_matches(&pattern, &text, Policy::LeftmostLongest);
    // `find` answers with the first match only, and `each line` can hold more.
    if !all {
        expected.truncate(1);
    }
    ensure(got.len() == expected.len(), "match-count")?;
    for (m, w) in got.iter().zip(&expected) {
        let captures: Vec<_> = m
            .captures
            .iter()
            .map(|c| c.as_ref().map(|r| (r.start, r.end)))
            .collect();
        ensure((m.span.start, m.span.end) == (w.start, w.end), "match-span")?;
        ensure(w.captures.contains(&captures), "captures")?;
    }
    Ok(())
}

// --- generate -----------------------------------------------------------------------

fn accepts(pattern: &Pattern, text: &str) -> bool {
    !all_matches(pattern, text, Policy::LeftmostLongest).is_empty()
}

fn budget() -> GenerationLimits {
    GenerationLimits {
        max_candidates: 2_000,
        max_results: 32,
        max_text_bytes: 64,
        max_work: 200_000,
        max_vm_steps: 2_000_000,
        max_states: 2_000,
        max_state_bytes: 1 << 20,
        max_length: 8,
        random_examples: 2,
    }
}

fn generate(data: &[u8], edges: &mut Edges) -> Result<(), &'static str> {
    let mut c = Bytes(data);
    let mut config = Config::default();
    if c.pick(2) == 0 {
        config = config.swarm(&mut c);
    }
    if c.pick(2) == 0 {
        config.features |= feature::EQUAL | feature::NESTED;
    }
    let extent = smith::extent(&mut c);
    let tree = smith::tree(&mut c, &config);
    if tree.count() > 40 {
        return Ok(());
    }
    let mut other = tree.clone();
    if c.pick(4) == 0 {
        other = smith::tree(&mut c, &config);
    } else {
        let mutation = MUTATIONS[c.pick(4) as usize];
        smith::mutate(&mut c, &mut other, mutation);
    }
    if other.count() > 40 {
        return Ok(());
    }
    let (first, second) = (tree.pattern(extent), other.pattern(extent));
    let Ok(one) = Generator::new(&first, limits(), budget()) else {
        edges.tree(&first, false);
        return Ok(());
    };
    edges.tree(&first, true);
    let can = parses(&tree) <= 500;
    match one.examples(&mut c) {
        Ok(examples) => {
            edges.add(&["examples"], examples.examples.len().min(8) as u64);
            for e in &examples.examples {
                edges.run(one.checked(), &e.text);
                ensure(
                    !can || e.text.len() > 24 || accepts(&first, &e.text),
                    "false-example",
                )?;
            }
            if let Ok(misses) = one.near_misses(&examples) {
                edges.add(&["misses"], misses.misses.len().min(8) as u64);
                for m in &misses.misses {
                    ensure(
                        !can || m.text.len() > 24 || !accepts(&first, &m.text),
                        "false-miss",
                    )?;
                }
            }
        }
        Err(e) => edges.add(&["examples-error", &format!("{e:?}")], 0),
    }
    let work = if c.pick(2) == 0 {
        Work::Find
    } else {
        Work::FindAll
    };
    if let Ok(worst) = one.worst_case(c.pick(32) as usize, work) {
        edges.add(&["worst"], u64::from(worst.steps.max(1).ilog2()));
        ensure(Some(worst.steps) <= worst.bound, "worst-over-bound")?;
    }
    let Ok(two) = Generator::new(&second, limits(), budget()) else {
        return Ok(());
    };
    let found = match compare(one.checked(), two.checked(), &budget()) {
        Ok(found) => found,
        Err(e) => return ensure(e != GenerateError::Invariant, "generate-invariant"),
    };
    edges.add(
        &["compared"],
        u64::from(found.only_first.is_some()) << 1 | u64::from(found.only_second.is_some()),
    );
    if !can || parses(&other) > 500 {
        return Ok(());
    }
    for (witness, mine) in [(&found.only_first, true), (&found.only_second, false)] {
        if let Some(w) = witness.as_ref().filter(|w| w.len() <= 24) {
            ensure(accepts(&first, w) == mine, "witness-first")?;
            ensure(accepts(&second, w) != mine, "witness-second")?;
        }
    }
    // A text on which they differ must not be missed within what was decided.
    let text = smith::text(&mut c, &Config::default(), 6);
    let (a, b) = (accepts(&first, &text), accepts(&second, &text));
    let length = text.chars().count();
    let decided = match found.coverage {
        Coverage::Complete => true,
        Coverage::UpToLength(n) => length <= n,
    };
    if a != b && decided {
        let witness = if a {
            &found.only_first
        } else {
            &found.only_second
        };
        let shortest = witness.as_ref().map(|w| w.chars().count());
        ensure(shortest.is_some_and(|n| n <= length), "difference-missed")?;
    }
    Ok(())
}

// --- budgets ------------------------------------------------------------------------

/// What an operation answered.
#[derive(Debug, PartialEq)]
enum Answer {
    Yes(bool),
    First(Option<Match>),
    All(Vec<Match>),
    Pieces(Vec<String>),
    Text(String),
}

fn answer(
    checked: &CheckedPattern,
    operation: Operation,
    text: &str,
    template: &[TemplatePart],
) -> Result<Answer, MatchError> {
    Ok(match operation {
        Operation::Matches => Answer::Yes(checked.is_match(text)?),
        Operation::Find => Answer::First(checked.find(text)?),
        Operation::FindAll => Answer::All(checked.find_all(text)?),
        Operation::Split => {
            Answer::Pieces(checked.split(text)?.into_iter().map(String::from).collect())
        }
        Operation::Replace => Answer::Text(checked.replace(text, template)?),
    })
}

/// What the unbreached operation consumed. `split` and `replace` report
/// nothing of their own; they search as `find_all` does.
fn consumed(checked: &CheckedPattern, operation: Operation, text: &str) -> Option<Usage> {
    match operation {
        Operation::Matches => checked.is_match_with_usage(text).ok().map(|(_, u)| u),
        Operation::Find => checked.find_with_usage(text).ok().map(|(_, u)| u),
        _ => checked.find_all_with_usage(text).ok().map(|(_, u)| u),
    }
}

/// Every budget a breach is made of.
const BUDGETS: [&str; 13] = [
    "steps",
    "decode",
    "input",
    "threads",
    "workspace",
    "matches",
    "output",
    "results",
    "template-parts",
    "compile-steps",
    "instructions",
    "nodes",
    "ambiguity-steps",
];

/// How a breached run's outcome reaches the caller. The product's is
/// unchanged; the negative control swallows errors here.
type Delivery = fn(Result<Answer, MatchError>) -> Result<Answer, MatchError>;

/// Run one operation, then run it again with one budget set **below what the
/// first run used**. The second must be that budget's typed error, never an
/// answer (a different one, "no match", or even the same one). Where the need
/// is measured exactly, a budget equal to it must give the first answer.
///
/// The compile-time budgets have no measured need (nodes aside): there a
/// tightened compile must either give the same answer or refuse with that
/// budget's diagnostic.
/// How a pattern is compiled. The product's is [`CheckedPattern::compile`]; a
/// negative control hands in a broken one.
type Compiler = fn(&Pattern, Limits) -> Compiled;

/// A budget on compiling: the field of [`Limits`] it names, the most the
/// target gives it, and the diagnostics a refusal for it may carry.
struct CompileBudget {
    set: fn(&mut Limits, u64),
    most: u64,
    expected: &'static [&'static str],
}

/// The compile budget called `which`, if it is one that reports no need.
fn compile_budget(which: &str) -> Option<CompileBudget> {
    let of = |set, most, expected| {
        Some(CompileBudget {
            set,
            most,
            expected,
        })
    };
    let generous = limits();
    match which {
        "compile-steps" => of(
            |l, n| l.max_compile_steps = n,
            generous.max_compile_steps,
            &["SFX-LIM-004", "SFX-LIM-007"],
        ),
        // The check's own form of a program is held to the same number.
        "instructions" => of(
            |l, n| l.max_instructions = n,
            generous.max_instructions,
            &["SFX-LIM-004", "SFX-LIM-007"],
        ),
        "ambiguity-steps" => of(
            |l, n| l.max_ambiguity_check_steps = n,
            generous.max_ambiguity_check_steps,
            &["SFX-LIM-007"],
        ),
        _ => None,
    }
}

impl CompileBudget {
    /// [`limits`] with this budget at `n`.
    fn at(&self, n: u64) -> Limits {
        let mut held = limits();
        (self.set)(&mut held, n);
        held
    }

    /// Bisect between a limit that does not compile and one that does:
    /// `Some((below, held))` where `below` is one less than the limit `held`
    /// compiled under. `None` if nothing at all is needed.
    fn edge(
        &self,
        pattern: &Pattern,
        compile: Compiler,
    ) -> Result<Option<(u64, CheckedPattern)>, &'static str> {
        if compile(pattern, self.at(0)).is_ok() {
            return Ok(None);
        }
        let mut held = compile(pattern, self.at(self.most)).map_err(|_| "budget-refused-enough")?;
        let (mut fails, mut passes) = (0, self.most);
        while passes - fails > 1 {
            let middle = fails + (passes - fails) / 2;
            match compile(pattern, self.at(middle)) {
                Ok(checked) => (passes, held) = (middle, checked),
                Err(_) => fails = middle,
            }
        }
        Ok(Some((fails, held)))
    }
}

/// An ambiguous pattern under `reject` is refused whatever the check's budget:
/// for the ambiguity if it got that far, and otherwise for the budget.
fn stays_refused(
    pattern: &Pattern,
    budget: &CompileBudget,
    roll: u64,
    edges: &mut Edges,
    compile: Compiler,
) -> Result<(), &'static str> {
    for tight in [0, roll % 400, roll] {
        let Err(e) = compile(pattern, budget.at(tight)) else {
            return Err("budget-ambiguous-accepted");
        };
        let id = e.id.as_str();
        if id == "SFX-LIM-007" {
            edges.add(&["breach", "ambiguous"], 0);
        } else {
            ensure(id.starts_with("SFX-AMBIG-"), "budget-wrong-diagnostic")?;
        }
    }
    Ok(())
}

/// A need known in advance. `k` sets, `n` times over, the whole under `{0,0}`:
///
/// ```text
/// Repeat{0,0}(Repeat{n,n}(Seq[set; k]))
/// ```
///
/// Nothing is written but the two anchors and `Match`, yet every node is
/// priced (SAFEX21): each set is one step, the sequence `k + 1`, and `n`
/// copies `(k + 2) × n + 1`; the copies are `k × n` instructions beside the
/// three.
fn dropped_subtree(
    which: &str,
    roll: u64,
    edges: &mut Edges,
    compile: Compiler,
) -> Result<(), &'static str> {
    let (k, n) = (1 + roll % 4, 2 + (roll / 4) % 399);
    let need = match which {
        "compile-steps" => (k + 2) * n + 1,
        "instructions" => k * n + 3,
        _ => return Ok(()),
    };
    let Some(budget) = compile_budget(which) else {
        return Ok(());
    };
    let mut ir = Ir::new();
    let sets: Vec<NodeId> = (0..k).map(|_| ir.set(&[('a', 'z')])).collect();
    let body = ir.seq(&sets);
    let copies = ir.repeat(body, n as u32, Some(n as u32));
    let none = ir.repeat(copies, 0, Some(0));
    let pattern = ir.finish(none, Extent::Search);
    compile(&pattern, budget.at(need)).map_err(|_| "budget-refused-enough")?;
    let Err(e) = compile(&pattern, budget.at(need - 1)) else {
        return Err("budget-not-enforced");
    };
    edges.add(&["breach", "dropped", which], 0);
    ensure(e.id.as_str() == "SFX-LIM-004", "budget-wrong-diagnostic")
}

fn budgets_delivering(
    data: &[u8],
    edges: &mut Edges,
    deliver: Delivery,
    compile: Compiler,
) -> Result<(), &'static str> {
    let mut c = Bytes(data);
    let which = BUDGETS[c.pick(BUDGETS.len() as u64) as usize];
    let pick_operation = c.pick(5);
    let below_by_one = c.pick(2) == 0;
    let roll = c.pick(1 << 16);
    let mut config = Config::default();
    if c.pick(2) == 0 {
        config = config.swarm(&mut c);
    }
    if c.pick(2) == 0 {
        config.features |= feature::EQUAL | feature::NESTED;
    }
    let extent = smith::extent(&mut c);
    let text = smith::text(
        &mut c,
        &Config {
            features: config.features | Config::default().features,
            ..Config::default()
        },
        32,
    );
    let tree = smith::tree(&mut c, &config);
    if tree.count() > 60 {
        return Ok(());
    }
    let mut pattern = tree.pattern(extent);
    if c.pick(4) == 0 {
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    let generous = limits();
    dropped_subtree(which, roll, edges, compile)?;
    let checked = match compile(&pattern, generous) {
        Ok(checked) => checked,
        Err(e) => {
            return match compile_budget(which) {
                Some(budget)
                    if which == "ambiguity-steps" && e.id.as_str().starts_with("SFX-AMBIG-") =>
                {
                    stays_refused(&pattern, &budget, roll, edges, compile)
                }
                _ => Ok(()),
            };
        }
    };

    // An operation the pattern allows, and that draws on this budget.
    let candidates: &[Operation] = match which {
        "matches" => &[Operation::FindAll, Operation::Split, Operation::Replace],
        "output" => &[Operation::Split, Operation::Replace],
        "results" => &[Operation::Find, Operation::FindAll, Operation::Split],
        "template-parts" => &[Operation::Replace],
        _ => &[
            Operation::Matches,
            Operation::Find,
            Operation::FindAll,
            Operation::Split,
            Operation::Replace,
        ],
    };
    let allowed: Vec<Operation> = candidates
        .iter()
        .copied()
        .filter(|&o| checked.allowed_operations().allows(o))
        .collect();
    if allowed.is_empty() {
        return Ok(());
    }
    let operation = allowed[pick_operation as usize % allowed.len()];
    edges.tree(&pattern, true);
    edges.add(&[which, &format!("{operation:?}")], 0);
    let template = [
        TemplatePart::Literal("<".into()),
        TemplatePart::Literal(">".into()),
    ];
    let baseline = match answer(&checked, operation, &text, &template) {
        Ok(baseline) => baseline,
        // The generous budgets ran out: already typed, nothing to tighten.
        Err(MatchError::LimitExceeded { .. }) => return Ok(()),
        Err(_) => return Err("unexpected-error"),
    };
    let Some(usage) = consumed(&checked, operation, &text) else {
        return Ok(());
    };
    // A limit below `need`; `None` if nothing was needed.
    let below = |need: u64| (need > 0).then(|| if below_by_one { need - 1 } else { roll % need });
    let matches = checked
        .allowed_operations()
        .allows(Operation::FindAll)
        .then(|| checked.find_all(&text).map(|all| all.len()));

    if which == "nodes" {
        // The need is exact: one node fewer must not compile.
        let Some(tight) = below(pattern.nodes.len() as u64) else {
            return Ok(());
        };
        let mut held = generous;
        held.max_ast_nodes = tight as usize;
        let Err(e) = compile(&pattern, held) else {
            return Err("budget-not-enforced");
        };
        edges.add(&["breach", which], 0);
        return ensure(e.id.as_str() == "SFX-LIM-002", "budget-wrong-diagnostic");
    }
    if let Some(budget) = compile_budget(which) {
        let refused = |e: safex_vm::CompileError| {
            ensure(
                budget.expected.contains(&e.id.as_str()),
                "budget-wrong-diagnostic",
            )
        };
        let same = |held: &CheckedPattern| {
            let got = deliver(answer(held, operation, &text, &template));
            ensure(got.as_ref() == Ok(&baseline), "budget-changed-answer")
        };
        // Some tight limit, wherever it falls.
        match compile(&pattern, budget.at(roll % 400)) {
            Err(e) => refused(e)?,
            Ok(held) => same(&held)?,
        }
        // And the edge: the smallest limit that compiles, and one less.
        let Some((under, held)) = budget.edge(&pattern, compile)? else {
            return Ok(());
        };
        same(&held)?;
        let Err(e) = compile(&pattern, budget.at(under)) else {
            return Err("budget-not-enforced");
        };
        edges.add(&["breach", which], 0);
        return refused(e);
    }

    // The run budgets: what was needed, whether that figure is exact for
    // this operation, the error, and how to set the limit.
    type Set = fn(&mut Limits, u64);
    let iterates = matches!(
        operation,
        Operation::FindAll | Operation::Split | Operation::Replace
    );
    let (need, exact, resource, set): (u64, bool, MatchResource, Set) = match which {
        "steps" if iterates => (
            usage.steps,
            // `replace` also pays for its template.
            operation != Operation::Replace,
            MatchResource::IterationSteps,
            |l, n| l.max_iteration_steps = n,
        ),
        "steps" => (usage.steps, true, MatchResource::MatchSteps, |l, n| {
            l.max_match_steps = n
        }),
        "decode" => (
            usage.decode_steps,
            true,
            MatchResource::DecodeSteps,
            |l, n| l.max_decode_steps = n,
        ),
        "input" => (
            text.len() as u64,
            true,
            MatchResource::InputBytes,
            |l, n| l.max_input_bytes = n as usize,
        ),
        "threads" => (
            usage.peak_threads as u64,
            true,
            MatchResource::LiveThreads,
            |l, n| l.max_live_threads = n as usize,
        ),
        // Not exact: an iteration's memo takes what the workspace leaves.
        "workspace" => (
            usage.workspace_bytes,
            false,
            MatchResource::WorkspaceBytes,
            |l, n| l.max_vm_workspace_bytes = n,
        ),
        "matches" => {
            let Some(Ok(count)) = matches else {
                return Ok(());
            };
            (count as u64, true, MatchResource::Matches, |l, n| {
                l.max_matches = n as usize
            })
        }
        "output" => {
            let bytes = match &baseline {
                Answer::Pieces(pieces) => pieces.iter().map(String::len).sum(),
                Answer::Text(out) => out.len(),
                _ => return Ok(()),
            };
            (bytes as u64, true, MatchResource::OutputBytes, |l, n| {
                l.max_output_bytes = n as usize
            })
        }
        "results" => {
            let limit: Set = |l, n| l.max_result_bytes = n as usize;
            // `find` returns at most one match, so its need is known exactly:
            // the match and one slot per capture. Iteration's is not
            // measured here: all that is known is that no result fits in
            // zero bytes. Where nothing matched there is nothing to hold.
            let (need, exact) = match &baseline {
                Answer::First(Some(found)) => {
                    let slot = std::mem::size_of::<Option<std::ops::Range<usize>>>();
                    let bytes = std::mem::size_of::<Match>() + found.captures.len() * slot;
                    (bytes as u64, true)
                }
                Answer::First(None) => (0, false),
                Answer::All(all) => (u64::from(!all.is_empty()), false),
                _ => (1, false),
            };
            (need, exact, MatchResource::ResultBytes, limit)
        }
        _ => (
            template.len() as u64,
            true,
            MatchResource::TemplateParts,
            |l, n| l.max_template_parts = n as usize,
        ),
    };
    let Some(tight) = below(need) else {
        return Ok(());
    };
    let mut held = generous;
    set(&mut held, tight);
    let breach = MatchError::LimitExceeded {
        resource,
        limit: tight,
    };
    match CheckedPattern::compile(&pattern, held) {
        // A program no call could run is refused up front.
        Err(e) => {
            edges.add(&["breach", which], 0);
            ensure(
                which == "workspace" && e.id.as_str() == "SFX-LIM-006",
                "budget-wrong-diagnostic",
            )?;
        }
        Ok(held) => {
            let got = deliver(answer(&held, operation, &text, &template));
            edges.add(&["breach", which], 0);
            ensure(got == Err(breach), "budget-not-typed")?;
        }
    }
    if exact {
        let mut enough = generous;
        set(&mut enough, need);
        let enough =
            CheckedPattern::compile(&pattern, enough).map_err(|_| "budget-refused-enough")?;
        let got = deliver(answer(&enough, operation, &text, &template));
        ensure(got.as_ref() == Ok(&baseline), "budget-breached-early")?;
    }
    Ok(())
}

fn budgets(data: &[u8], edges: &mut Edges) -> Result<(), &'static str> {
    budgets_delivering(data, edges, |outcome| outcome, CheckedPattern::compile)
}

/// Broken on purpose: a budget error is handed on as "no match".
fn budgets_swallowed(data: &[u8], edges: &mut Edges) -> Result<(), &'static str> {
    let swallow: Delivery = |outcome| match outcome {
        Err(MatchError::LimitExceeded { .. }) => Ok(Answer::Yes(false)),
        other => other,
    };
    budgets_delivering(data, edges, swallow, CheckedPattern::compile)
}

/// Broken on purpose: a check that ran out of budget passes the pattern.
fn exhaustion_accepted(pattern: &Pattern, limits: Limits) -> Compiled {
    match CheckedPattern::compile(pattern, limits) {
        Err(e) if e.id.as_str() == "SFX-LIM-007" => {
            let mut unchecked = pattern.clone();
            unchecked.policies.ambiguity = AmbiguityPolicy::Report;
            CheckedPattern::compile(&unchecked, limits)
        }
        other => other,
    }
}

/// Broken on purpose: one node's steps are never refused; the total still is.
fn node_steps_unchecked(pattern: &Pattern, mut limits: Limits) -> Compiled {
    let result = CheckedPattern::compile(pattern, limits);
    match result {
        Err(e) if e.id.as_str() == "SFX-LIM-004" && !e.path.is_empty() => {
            limits.max_compile_steps = limits.max_compile_steps.max(1 << 20);
            CheckedPattern::compile(pattern, limits)
        }
        other => other,
    }
}

/// The fuzzer bytes of the two tests below: seeded, so the same every run.
fn random_inputs() -> impl Iterator<Item = Vec<u8>> {
    let mut random = 0x5AFE_2100_0B0D_u64;
    (0..20_000).map(move |_| {
        (0..96)
            .map(|_| {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                (random >> 24) as u8
            })
            .collect()
    })
}

/// Does `budgets` ever make this complaint about a broken compiler?
fn complains(compile: Compiler, complaint: &str) -> bool {
    random_inputs().any(|data| {
        let result = budgets_delivering(&data, &mut Edges::default(), |outcome| outcome, compile);
        result == Err(complaint)
    })
}

#[test]
fn an_accepted_ambiguity_exhaustion_is_caught() {
    assert!(complains(exhaustion_accepted, "budget-ambiguous-accepted"));
}

#[test]
fn an_unchecked_node_budget_is_caught() {
    assert!(complains(node_steps_unchecked, "budget-not-enforced"));
}

/// The negative control of `budgets`: swallowing a breach is caught.
#[test]
fn a_swallowed_budget_error_is_caught() {
    let (report, _, _) = campaign(budgets_swallowed, &seeds("budgets"), 2_000, true);
    assert!(report
        .crashes
        .iter()
        .any(|crash| crash.kind == FID_FUZZ_CRASH));
}

/// The target reaches a breach of every budget it names, so none of its
/// assertions is idle.
#[test]
fn every_budget_is_breached() {
    let mut seen = std::collections::BTreeSet::new();
    for data in random_inputs() {
        let mut edges = Edges::default();
        assert_eq!(budgets(&data, &mut edges), Ok(()), "{data:?}");
        seen.extend(edges.0);
    }
    // Each budget, and the cases whose need is known in advance.
    let known: [&[&str]; 3] = [
        &["breach", "ambiguous"],
        &["breach", "dropped", "compile-steps"],
        &["breach", "dropped", "instructions"],
    ];
    let each = BUDGETS.map(|which| vec!["breach", which]);
    for parts in each.iter().map(Vec::as_slice).chain(known) {
        let mut breach = Edges::default();
        breach.add(parts, 0);
        assert!(seen.contains(&breach.0[0]), "nothing reaches {parts:?}");
    }
}

// --- The campaigns ------------------------------------------------------------------

/// An execution slower than this is reported as a timeout.
const SLOW: Duration = Duration::from_secs(20);

/// One execution: the target's complaint or panic as the engine's outcome.
fn execute(target: Target, data: &[u8], edges: &mut Edges) -> FuzzOutcome {
    let started = Instant::now();
    match catch_unwind(AssertUnwindSafe(|| target(data, edges))) {
        Ok(Ok(())) if started.elapsed() > SLOW => FuzzOutcome::Timeout,
        Ok(Ok(())) => FuzzOutcome::Pass,
        Ok(Err(complaint)) => FuzzOutcome::Crash {
            kind: FID_FUZZ_CRASH.into(),
            frames: vec![complaint.into()],
        },
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            // Without the numbers and anything quoted from the input, so that
            // one bug has one signature.
            let stable: String = message
                .split(['"', '{', '[', ':'])
                .next()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_ascii_digit())
                .collect();
            FuzzOutcome::Crash {
                kind: FID_FUZZ_PANIC.into(),
                frames: vec![stable],
            }
        }
    }
}

fn seeds(name: &str) -> Vec<Vec<u8>> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fuzz_seeds")
        .join(name);
    let mut paths: Vec<_> = std::fs::read_dir(&directory)
        .expect("the seed directory")
        .map(|entry| entry.expect("a seed").path())
        .collect();
    // The same order everywhere: the campaign is deterministic.
    paths.sort();
    assert!(!paths.is_empty(), "no seeds for {name}");
    paths
        .iter()
        .map(|p| std::fs::read(p).expect("a readable seed"))
        .collect()
}

/// Run `iterations` of `target`. Every edge seen is counted; only a guided
/// campaign tells the engine, so only it keeps the inputs that found them.
fn campaign(
    target: Target,
    corpus: &[Vec<u8>],
    iterations: usize,
    guided: bool,
) -> (FuzzReport, usize, Duration) {
    let (mut executions, mut slowest) = (0_u64, Duration::ZERO);
    let started = Instant::now();
    let options = FuzzOptions {
        max_iterations: iterations,
        seed: 0x5AFE_2100_0006,
        ..FuzzOptions::default()
    };
    let mut seen = CoverageBitmap::new();
    let report = fuzz::fuzz_target(corpus, &options, |input, coverage: &mut CoverageBitmap| {
        let mut edges = Edges::default();
        let begun = Instant::now();
        let outcome = execute(target, input, &mut edges);
        slowest = slowest.max(begun.elapsed());
        seen.admit_trace(&edges.0);
        executions += 1;
        // A long campaign says where it is: the engine itself cannot.
        if executions.is_multiple_of(250_000) {
            println!(
                "FUZZ-AT | {executions} executions | {} edges | slowest {} ms | {:.0} s",
                seen.count(),
                slowest.as_millis(),
                started.elapsed().as_secs_f64()
            );
        }
        if guided {
            coverage.admit_trace(&edges.0);
        }
        outcome
    });
    (report, seen.count(), slowest)
}

/// Fuzz `name` from its seeds and report; panics unless the campaign is clean.
fn clean(name: &str, target: Target, iterations: usize) {
    let corpus = seeds(name);
    let started = Instant::now();
    let (report, edges, slowest) = campaign(target, &corpus, iterations, true);
    println!(
        "FUZZ | {name} | {} iterations | {} seeds, {} admitted | {edges} edges | \
         {} crashes, {} timeouts, {} out of memory | slowest {} ms | {:.1} s",
        report.iterations,
        corpus.len(),
        report.admitted_seeds,
        report.crashes.len(),
        report.timeouts,
        report.ooms,
        slowest.as_millis(),
        started.elapsed().as_secs_f64(),
    );
    for (at, crash) in report.crashes.iter().enumerate() {
        let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("{name}-{}", crash.signature));
        let _ = std::fs::write(&file, &crash.minimal_input);
        println!(
            "{}",
            format_tap_failure(at + 1, name, &crash.kind, &crash.signature)
        );
    }
    assert!(report.is_clean(), "{name}: the campaign found something");
}

/// A bounded campaign's iterations: a tenth in an unoptimised build, which is
/// many times slower.
fn bounded(iterations: usize) -> usize {
    if cfg!(safex_unoptimised) {
        iterations / 10
    } else {
        iterations
    }
}

/// The length of a long campaign.
fn long() -> usize {
    std::env::var("SAFEX_FUZZ_ITERATIONS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(200_000)
}

#[test]
fn bounded_ir_bytes() {
    clean("ir_bytes", ir_bytes, bounded(100_000));
}

#[test]
fn bounded_smith_ops() {
    clean("smith_ops", smith_ops, bounded(30_000));
}

#[test]
fn bounded_differential() {
    clean("differential", differential, bounded(40_000));
}

#[test]
fn bounded_generate() {
    clean("generate", generate, bounded(4_000));
}

#[test]
fn bounded_budgets() {
    clean("budgets", budgets, bounded(20_000));
}

#[test]
#[ignore = "a long campaign, for evidence runs"]
fn long_budgets() {
    clean("budgets", budgets, long());
}

#[test]
#[ignore = "a long campaign, for evidence runs"]
fn long_ir_bytes() {
    clean("ir_bytes", ir_bytes, long());
}

#[test]
#[ignore = "a long campaign, for evidence runs"]
fn long_smith_ops() {
    clean("smith_ops", smith_ops, long());
}

#[test]
#[ignore = "a long campaign, for evidence runs"]
fn long_differential() {
    clean("differential", differential, long());
}

#[test]
#[ignore = "a long campaign, for evidence runs"]
fn long_generate() {
    clean("generate", generate, long());
}

/// The signal has to steer: with the same seed and the same number of
/// iterations, keeping inputs that found something new reaches more.
#[test]
fn coverage_feedback_reaches_more_than_none() {
    let corpus = vec![vec![0_u8; 64]];
    let (guided, found, _) = campaign(smith_ops, &corpus, 3_000, true);
    let (blind, stumbled, _) = campaign(smith_ops, &corpus, 3_000, false);
    println!(
        "FUZZ | feedback | guided {found} edges, {} admitted | blind {stumbled} edges, {} admitted",
        guided.admitted_seeds, blind.admitted_seeds
    );
    assert!(guided.admitted_seeds > blind.admitted_seeds);
    assert!(found > stumbled, "guided {found}, blind {stumbled}");
}

/// Broken on purpose: it panics once the bytes `S`, `X` stand side by side.
/// The first of the two is an edge of its own, so the search can climb.
fn sabotaged(data: &[u8], edges: &mut Edges) -> Result<(), &'static str> {
    edges.add(&["length"], data.len().min(16) as u64);
    if let Some(at) = data.iter().position(|&b| b == b'S') {
        edges.add(&["saw the first"], 0);
        assert!(data.get(at + 1) != Some(&b'X'), "sabotage");
    }
    Ok(())
}

/// The negative control: the engine finds a planted fault from a seed that does
/// not trigger it, keeps one record for it, shrinks the input and reports it
/// without the bytes.
#[test]
fn a_planted_fault_is_found_deduplicated_and_minimized() {
    let corpus = vec![b"SAFEX".to_vec()];
    let (report, _, _) = campaign(sabotaged, &corpus, 20_000, true);
    assert!(!report.is_clean());
    assert_eq!(report.crashes.len(), 1, "one bug, one record");
    let crash = &report.crashes[0];
    assert!(crash.hits > 1, "found again, and deduplicated");
    assert_eq!(crash.minimal_input, b"SX");
    let line = format_tap_failure(1, "sabotaged", &crash.kind, &crash.signature);
    assert!(!line.contains("SX"), "{line}");
    assert_eq!(
        line,
        format!("not ok 1 - sabotaged [fuzz-panic:{}]", crash.signature)
    );
}
