#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # A bound value is read once per mount, not once per read (#22434)
//!
//! Before substitution, the hygiene pass asks each callee `For` which
//! consumer names substitution would bring into its body (UI34 § "Hygiene").
//! It used to answer by re-scanning the whole bound value every time the
//! body read it: re-tokenising it, camelCasing every name and inserting
//! each into a set. It asked again for every enclosing loop, once to look
//! for a capture and once more to rename. The cost was reads × names in the
//! value × loop depth, and none of it was charged, because it runs before
//! `rewrite_bindings`' byte check. The third review of PR #22356 measured,
//! in release:
//!
//! - one loop with K reads of a V-name value: 36.7 s at K = V = 16,000;
//! - the same with the value written by the package itself: 22.2 s;
//! - 60 nested loops: 91.7 s at K = V = 4,000.
//!
//! Now each binding's names are found once per mount. A loop collects the
//! set of bindings its body reads, and its binders (at most two, UI29 §3.1)
//! are looked up in those bindings' names. The caller's child names are
//! looked up where they are, not copied into each loop's set.
//!
//! | CWE     | input                                                         | test |
//! |---------|---------------------------------------------------------------|------|
//! | CWE-407 | 8,000 reads of an 8,000-name consumer value in one loop        | `many_reads_of_a_long_value_*` |
//! | CWE-407 | the same value written by the package, not the consumer        | `a_package_s_own_long_value_*` |
//! | CWE-407 | 2,000 reads of a 2,000-name value under 59 nested loops         | `reads_under_a_deep_nest_*` |
//! | CWE-407 | 90,000 spliced child names under 59 loops, against one loop    | `spliced_children_under_a_deep_nest_*` |
//! | CWE-407 | 2,000 reads of a value capturing all 20 loops, so all renamed  | `a_value_that_captures_every_loop_*` |
//! | CWE-400 | the K × V output is refused by the byte budget, not built      | every test that resolves past it |
//!
//! Each timing but the child-name one is against the same layout bound to
//! a literal (`"x"`), which brings no names, so it measures the reads
//! alone; its bound is 2× the literal run plus 1.5 s, fastest of three runs
//! each. The child-name timing
//! is against the same children under one loop, the fastest of three runs
//! each, with a bound of 1.5× plus 250 ms. The 2× bound is the one
//! `hygiene_cost.rs` uses. Renaming in deep nests still costs
//! O(body × depth) and is tracked by #22491; it is why the capturing test
//! stops at 20 loops. The capture tests at the end pin that the names found
//! once are the names that were found per read.

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mosaic_package_resolver::{LayoutPackageResolver, LayoutResolveError, ResolveBudget};
use moslayout_compiler::{LayoutDef, LayoutNode, LayoutPropValue};
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-reads";
const ONE_MEGABYTE: usize = 1 << 20;

/// Held by each test for its whole run, so no test runs beside a
/// measurement.
static TIMING: Mutex<()> = Mutex::new(());

/// A package exporting each `(name, mil, mll)` component.
fn write_package(root: &Path, components: &[(&str, &str, &str)]) {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    let exports = components
        .iter()
        .map(|(name, _, _)| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        pkg.join("mosaic-package.toml"),
        format!(
            "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
             license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
             [dependencies]\n\n[kernel]\nversion = \"1\"\n"
        ),
    )
    .unwrap();
    for (name, mil, mll) in components {
        fs::write(pkg.join(format!("src/{name}.mil")), mil).unwrap();
        fs::write(pkg.join(format!("src/{name}.mll")), mll).unwrap();
    }
}

/// Resolve `consumer` against the package, on a 1 MB stack.
fn resolve(
    components: &[(&str, &str, &str)],
    consumer: String,
) -> Result<LayoutDef, LayoutResolveError> {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), components);
    let root = tmp.path().to_path_buf();
    std::thread::Builder::new()
        .stack_size(ONE_MEGABYTE)
        .spawn(move || {
            let ast = moslayout_compiler::parse_layout(&consumer).expect("consumer parses");
            let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
            LayoutPackageResolver::new(vec![root])
                .with_budget(ResolveBudget::DEFAULT)
                .resolve(&mut layout)
                .map(|()| layout)
        })
        .unwrap()
        .join()
        .expect("resolution must not panic")
}

const CARD_MIL: &str = "component Card { slot title : text ; slot rows : list<text> ; }";
/// Card with a child mount: the caller's children splice into its loops.
const CARD_CHILDREN_MIL: &str =
    "component Card { slot title : text ; slot rows : list<text> ; slot children : node ; }";

/// `depth` nested loops (`r0 … r{depth-1}`) around `reads` reads of
/// `title`, plus the child mount when `children` is set.
fn card(depth: usize, reads: usize, children: bool) -> String {
    let open: String = (0..depth)
        .map(|level| format!("For(each:slot:rows,as:r{level}){{\n"))
        .collect();
    let body = "Text(content:title)\n".repeat(reads);
    let mount = if children { "slot: children\n" } else { "" };
    format!(
        "layout Card {{ Column {{\n{open}{body}{mount}{}}} }}",
        "}\n".repeat(depth)
    )
}

/// An expression naming the consumer slot `items` `names` times.
fn long_value(names: usize) -> String {
    let terms = vec!["slot:items"; names].join(" || ");
    format!("( {terms} )")
}

/// Time `run(literal)` and `run(hostile)` three times each, alternating,
/// and require the hostile run's fastest to cost at most 2× plus 1.5 s the
/// literal run's fastest. A minimum over several runs shrugs off a busy
/// machine: a single sample failed once on correct code in a debug build
/// with every core loaded twice over. Returns the last hostile result.
fn assert_reads_are_cheap<T>(name: &str, run: impl Fn(&str) -> T, hostile: &str) -> T {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut plain = Duration::MAX;
    let mut read = Duration::MAX;
    let mut out = None;
    for _ in 0..3 {
        let started = Instant::now();
        run("\"x\"");
        plain = plain.min(started.elapsed());
        let started = Instant::now();
        out = Some(run(hostile));
        read = read.min(started.elapsed());
    }
    let bound = plain * 2 + Duration::from_millis(1_500);
    assert!(
        read <= bound,
        "{name}: took {read:?} at best; the same layout bound to a literal took \
         {plain:?} at best (bound {bound:?})"
    );
    out.expect("three runs")
}

/// The output of `K` reads of a value this long is far past the byte
/// budget: the refusal must come from the budget, not from the reads.
fn assert_refused_by_the_byte_budget(result: Result<LayoutDef, LayoutResolveError>) {
    let error = result.expect_err("K copies of the value are past max_bytes");
    let text = error.to_string();
    assert!(text.contains("byte"), "refused for another reason: {text}");
}

// ---------------------------------------------------------------------------
// Reads cost the read, not the value read
// ---------------------------------------------------------------------------

/// One loop reading `title` 8,000 times, `title` bound to an 8,000-name
/// value: 64 million name inserts before the fix (7.05 s in release).
#[test]
fn many_reads_of_a_long_value_cost_one_scan_of_it() {
    let card = card(1, 8_000, false);
    let components = [("Card", CARD_MIL, card.as_str())];
    let result = assert_reads_are_cheap(
        "8,000 reads of an 8,000-name value",
        |title: &str| {
            resolve(
                &components,
                format!(
                    "layout Demo {{ pkg::{PKG}::Card ( title: {title} , rows: slot: items ) }}"
                ),
            )
        },
        &long_value(8_000),
    );
    assert_refused_by_the_byte_budget(result);
}

/// The same reads, with the long value written by the package: `Outer`
/// mounts `Card` with it, so a consumer that only mounts `Outer` pays for
/// it (22.2 s in release before the fix).
#[test]
fn a_package_s_own_long_value_costs_one_scan_of_it() {
    let card = card(1, 8_000, false);
    let outer_mil = "component Outer { slot rows : list<text> ; slot items : text ; }";
    let outer = |title: &str| {
        format!(
            "layout Outer {{ Column {{ pkg::{PKG}::Card ( title: {} , rows: slot: rows ) }} }}",
            title.replace("slot:items", "slot: items")
        )
    };
    let result = assert_reads_are_cheap(
        "8,000 reads of a package's own 8,000-name value",
        |title: &str| {
            let outer = outer(title);
            let components = [
                ("Card", CARD_MIL, card.as_str()),
                ("Outer", outer_mil, outer.as_str()),
            ];
            resolve(
                &components,
                format!("layout Demo {{ pkg::{PKG}::Outer ( rows: slot: rows , items: \"x\" ) }}"),
            )
        },
        &long_value(8_000),
    );
    assert_refused_by_the_byte_budget(result);
}

/// 2,000 reads of a 2,000-name value under 59 nested loops: the value was
/// re-scanned for each read under each enclosing loop, twice (22.7 s in
/// release at 60 loops). 59, not 60: a debug build's parse of a deeper
/// callee overflows this test's 1 MB stack (#22433).
#[test]
fn reads_under_a_deep_nest_cost_one_scan_of_the_value() {
    let card = card(59, 2_000, false);
    let components = [("Card", CARD_MIL, card.as_str())];
    let result = assert_reads_are_cheap(
        "2,000 reads of a 2,000-name value under 59 loops",
        |title: &str| {
            resolve(
                &components,
                format!(
                    "layout Demo {{ pkg::{PKG}::Card ( title: {title} , rows: slot: items ) }}"
                ),
            )
        },
        &long_value(2_000),
    );
    assert_refused_by_the_byte_budget(result);
}

/// 90,000 caller child names under 59 nested loops: every enclosing loop
/// copied all of them into its own set (3.21 s in release, against 1.58 s
/// under one loop). The names are spread over 300 spliced children of 300
/// names each, so resolving the children stays cheap and the copy shows.
/// The control splices the same children under one loop: depth must cost
/// nothing. Both bind `title` to a literal, so only the depth differs.
/// Ignored in debug builds: on a machine with every core busy, the unoptimised
/// 59-loop run measured 1.7-2.0× the one-loop run on the fixed code, as
/// much as the old code's copy costs, so the bound cannot tell them apart.
/// Optimised, the fixed code stays under the bound with every core busy.
/// `BUILD` runs this file with `--release`, so the test still runs in CI.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "timing needs an optimised build; BUILD runs it with --release"
)]
fn spliced_children_under_a_deep_nest_are_not_copied_per_loop() {
    let children: String = (0..300)
        .map(|child| {
            let names = (0..300)
                .map(|k| format!("n{child}x{k}"))
                .collect::<Vec<_>>()
                .join(" || ");
            format!("Text ( content: ( {names} ) )\n")
        })
        .collect();
    let at_depth = |depth: usize| {
        let card = card(depth, 1, true);
        let components = [("Card", CARD_CHILDREN_MIL, card.as_str())];
        resolve(
            &components,
            format!(
                "layout Demo {{ pkg::{PKG}::Card ( title: \"x\" , rows: slot: items ) {{\n\
                 {children}}} }}"
            ),
        )
    };
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // Alternate the two runs and keep each one's fastest: a minimum over
    // several runs shrugs off a busy machine, where one slow run would not.
    let mut shallow = Duration::MAX;
    let mut deep = Duration::MAX;
    for _ in 0..3 {
        let started = Instant::now();
        at_depth(1).expect("90,000 child names splice under one loop");
        shallow = shallow.min(started.elapsed());
        let started = Instant::now();
        at_depth(59).expect("90,000 child names splice under 59 loops");
        deep = deep.min(started.elapsed());
    }
    // The fix makes depth free: the two runs differ by noise (0.81-1.21×
    // over 8 debug runs). Before it, 59 loops cost about 2.2× one loop, in
    // debug and in release.
    let bound = shallow * 3 / 2 + Duration::from_millis(250);
    assert!(
        deep <= bound,
        "90,000 child names: 59 loops took {deep:?} at best, one loop took \
         {shallow:?} at best (bound {bound:?})"
    );
}

/// A long value that captures at every level: `title` names every binder
/// of the Card's 20 loops, so each loop is renamed. Renaming must not
/// re-scan the value per read either (#22434 review): 2,000 reads of a
/// 2,000-name capturing value under 20 loops costs what the literal does,
/// plus the renames.
#[test]
fn a_value_that_captures_every_loop_is_renamed_in_one_scan() {
    let depth = 20;
    let card = card(depth, 2_000, false);
    let components = [("Card", CARD_MIL, card.as_str())];
    let open: String = (0..depth)
        .map(|level| format!("For ( each: slot: items , as: r{level} ) {{ "))
        .collect();
    let close = "} ".repeat(depth);
    let every_binder = (0..depth)
        .map(|level| format!("r{level}"))
        .collect::<Vec<_>>()
        .join(" || ");
    let value = format!(
        "( {} )",
        vec![every_binder.as_str(); 2_000 / depth].join(" || ")
    );
    let result = assert_reads_are_cheap(
        "2,000 reads of a 2,000-name value capturing all 20 loops",
        |title: &str| {
            resolve(
                &components,
                format!(
                    "layout Demo {{ {open}pkg::{PKG}::Card ( title: {title} , \
                     rows: slot: items ) {close}}}"
                ),
            )
        },
        &value,
    );
    assert_refused_by_the_byte_budget(result);
}

// ---------------------------------------------------------------------------
// The names found once are the names that were found per read
// ---------------------------------------------------------------------------

/// Every `For`'s `as:` binding, in document order.
fn binders(layout: &LayoutDef) -> Vec<String> {
    fn walk(node: &LayoutNode, out: &mut Vec<String>) {
        if node.tag == "For" {
            for prop in &node.props {
                if let ("as", LayoutPropValue::Keyword(name)) = (prop.name.as_str(), &prop.value) {
                    out.push(name.clone());
                }
            }
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(&layout.root, &mut out);
    out
}

/// Resolve a Card whose loops bind `r0 … r{depth-1}` and read `title` once,
/// with `title` bound to `value`, inside the consumer's own loop over
/// `outer_binders` (so the value may name them).
fn binders_after(depth: usize, value: &str) -> Vec<String> {
    let card = card(depth, 1, false);
    let components = [("Card", CARD_MIL, card.as_str())];
    let consumer = format!(
        "layout Demo {{ For ( each: slot: items , as: r1 ) {{ \
         For ( each: slot: items , as: r2 ) {{ \
         pkg::{PKG}::Card ( title: {value} , rows: slot: items ) }} }} }}"
    );
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    binders(&resolve(&components, consumer).expect("resolves"))
}

/// A name the value brings is renamed in every loop it would capture, and
/// only there: `r1` is read under three loops, but only the one binding
/// `r1` captures it. A value read twice is still one set of names.
#[test]
fn a_value_s_names_capture_exactly_the_loops_they_did() {
    let out = binders_after(3, "( r1 || r1 )");
    assert_eq!(
        out,
        ["r1", "r2", "r0", "r1-in1", "r2"],
        "consumer loops, then Card's r0, r1 renamed, r2 untouched"
    );
}

/// Negative control: a literal brings no names, so nothing is renamed.
#[test]
fn a_literal_value_renames_nothing() {
    let out = binders_after(3, "\"r1 r2\"");
    assert_eq!(out, ["r1", "r2", "r0", "r1", "r2"]);
}

/// Every name in the value is found, not just the first: `r2` is the last
/// of several names and still captures.
#[test]
fn the_last_name_in_a_value_captures_too() {
    let out = binders_after(3, "( slot: items || r1 || r2 )");
    assert_eq!(out, ["r1", "r2", "r0", "r1-in1", "r2-in1"]);
}

/// A name the callee's loop binds itself is its own loop variable, not a
/// read of the binding with that name: a bare `title` under a loop binding
/// `title` reads the loop, so the bound value brings nothing.
#[test]
fn a_bare_name_a_loop_binds_is_not_a_read() {
    let card = "layout Card { Column { For ( each: slot: rows , as: r1 ) { \
                For ( each: slot: rows , as: title ) { Text ( content: ( title ) ) } } } }";
    let components = [("Card", CARD_MIL, card)];
    let consumer = format!(
        "layout Demo {{ For ( each: slot: items , as: r1 ) {{ \
         pkg::{PKG}::Card ( title: r1 , rows: slot: items ) }} }}"
    );
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let out = binders(&resolve(&components, consumer).expect("resolves"));
    assert_eq!(out, ["r1", "r1", "title"], "nothing reads the bound `r1`");
}

/// Resolve `card` (a Card layout) mounted with `title: <value>` inside the
/// consumer's loop binding `consumer_binder`, and return every `as:`.
fn binders_of(card: &str, consumer_binder: &str, value: &str) -> Vec<String> {
    let components = [("Card", CARD_MIL, card)];
    let consumer = format!(
        "layout Demo {{ For ( each: slot: items , as: {consumer_binder} ) {{ \
         pkg::{PKG}::Card ( title: {value} , rows: slot: items ) }} }}"
    );
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    binders(&resolve(&components, consumer).expect("resolves"))
}

/// A loop's own binder shadows the binding of the same name in its own
/// body: `For ( as: title ) { ( title ) }` reads the loop variable, so the
/// consumer's `title` (bound to its own `title`) is never brought in and
/// the loop keeps its name. Judging the body without the loop's binders
/// would rename it for nothing.
#[test]
fn a_loop_s_own_binder_shadows_a_binding_in_its_body() {
    let card = "layout Card { Column { For ( each: slot: rows , as: title ) { \
                Text ( content: ( title ) ) } } }";
    assert_eq!(binders_of(card, "title", "title"), ["title", "title"]);
}

/// A `slot:` name inside an expression is a read: `( slot: title == "a" )`
/// brings the consumer's `r1` into the loop binding `r1`, which is renamed.
#[test]
fn a_slot_name_in_an_expression_is_a_read() {
    let card = "layout Card { Column { For ( each: slot: rows , as: r1 ) { \
                Text ( content: ( slot: title == \"a\" ) ) } } }";
    assert_eq!(binders_of(card, "r1", "r1"), ["r1", "r1-in1"]);
}
