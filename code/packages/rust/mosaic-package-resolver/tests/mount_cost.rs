#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # What a mount may cost besides its text (#22374, UI34 §5.1.1)
//!
//! A mount is charged its callee's layout. It also did work in proportion
//! to the callee's *interface*, which the layout need not mention:
//! - it copied every default binding;
//! - it matched each call-site prop against the whole slot list;
//! - it walked every slot for `one-of` values.
//!
//! The scope check copied and scanned slot lists for every bare word at a
//! call site. 38,000 defaulted slots and a one-node layout, mounted 99,000
//! times, took 505 s.
//!
//! | CWE      | attack                                               | test |
//! |----------|------------------------------------------------------|------|
//! | CWE-1050 | 5,000 mounts of a component with 20,000 defaults     | `a_mount_does_not_copy_*` |
//! | CWE-407  | 10 props × 5,000 call sites against 35,000 slots     | `a_call_site_s_props_*` |
//! | CWE-407  | 40,000 bare `one-of` words against 35,000 slots      | `a_bare_word_*` |
//!
//! Each timing is the cost of extra call sites, against the same shape with
//! a one-slot interface, so the bound is about the interface's size, not the
//! machine or the one compile of a large `.mil`. The equivalence
//! tests pin that cutting the defaults down changes no output.

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mosaic_package_resolver::{LayoutPackageResolver, LayoutResolveError, ResolveBudget};
use moslayout_compiler::{LayoutDef, LayoutNode, LayoutPropValue};
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-mounts";
const ONE_MEGABYTE: usize = 1 << 20;

/// Held by each test for its whole run.
static TIMING: Mutex<()> = Mutex::new(());

fn write_package(root: &Path, components: &[(String, String, String)]) {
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

fn resolve(
    components: Vec<(String, String, String)>,
    consumer: String,
) -> Result<LayoutDef, LayoutResolveError> {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), &components);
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

fn component(name: &str, mil: &str, mll: &str) -> (String, String, String) {
    (name.to_string(), mil.to_string(), mll.to_string())
}

fn consumer(call: &str) -> String {
    format!("layout Demo {{ pkg::{PKG}::{call} }}")
}

/// `n` defaulted text slots `s0 … s(n-1)`.
fn defaulted(n: usize) -> String {
    (0..n)
        .map(|k| format!("slot s{k} : text = \"d\" ; "))
        .collect()
}

/// `W` holds `calls` copies of `call`.
fn holder(call: &str, calls: usize) -> (String, String, String) {
    let body = format!("{call}\n").repeat(calls);
    component(
        "W",
        "component W { }",
        &format!("layout W {{ Column {{\n{body}}} }}"),
    )
}

/// What `calls` more call sites cost against an interface of `slots`:
/// `run(slots, calls)` minus `run(slots, 1)`, so compiling the `.mil` once,
/// which does grow with it, is not counted.
fn marginal(run: &impl Fn(usize, usize) -> Duration, slots: usize, calls: usize) -> Duration {
    let one = run(slots, 1);
    run(slots, calls).saturating_sub(one)
}

/// Require `calls` call sites against an interface of `large_slots` to cost
/// at most 2× plus 1.5 s what they cost against a one-slot interface. Both
/// include parsing the call sites, which is the same for either; only the
/// work that grows with the interface separates them. The 1.5 s absorbs
/// the noise of subtracting two runs that each compile a 20,000-slot
/// `.mil`; the old code exceeded every bound by 4× or more.
///
/// The small and large measurements alternate, three rounds of each, and
/// each keeps its fastest. Both runs behind a large measurement compile the
/// same 20,000-slot `.mil`, so one run slowed by the machine (another
/// process, a page-fault storm, a virus scanner) moves the difference by as
/// much as it was slowed; the fastest round is the one the machine disturbed
/// least, and alternating means a burst of load slows both shapes rather
/// than only the one that happened to be running. A single sample of each
/// failed on correct code on a loaded Windows runner: 3.77 s against a
/// 1.87 s bound.
///
/// Every test in this file takes [`TIMING`], so none runs beside a
/// measurement: a test sharing the machine with another would measure
/// both.
fn assert_interface_size_does_not_matter(
    name: &str,
    large_slots: usize,
    calls: usize,
    run: impl Fn(usize, usize) -> Duration,
) {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut small = Duration::MAX;
    let mut large = Duration::MAX;
    for _ in 0..3 {
        small = small.min(marginal(&run, 1, calls));
        large = large.min(marginal(&run, large_slots, calls));
    }
    let bound = small * 2 + Duration::from_millis(1_500);
    eprintln!(
        "{name}: {calls} call sites cost {large:?} against {large_slots} slots and \
         {small:?} against 1, fastest of three (bound {bound:?})"
    );
    assert!(
        large <= bound,
        "{name}: {calls} call sites cost {large:?} against {large_slots} slots and \
         {small:?} against 1, fastest of three (bound {bound:?})"
    );
}

// ---------------------------------------------------------------------------
// The cost does not grow with the interface
// ---------------------------------------------------------------------------

/// 5,000 mounts of a one-node component that declares `slots` defaults.
/// Copying every default made this 100 million map entries.
#[test]
fn a_mount_does_not_copy_defaults_its_layout_never_reads() {
    assert_interface_size_does_not_matter("defaults", 20_000, 5_000, |slots, calls| {
        let components = vec![
            component(
                "V",
                &format!("component V {{ {}}}", defaulted(slots)),
                "layout V { Box }",
            ),
            holder("V", calls),
        ];
        let started = Instant::now();
        let out = resolve(components, consumer("W"));
        assert!(out.is_ok(), "{out:?}");
        started.elapsed()
    });
}

/// 5,000 call sites, each binding the *last* 10 of the slots a component
/// declares. Matching a prop against the slot list stops at the slot it
/// names, so binding the last ones makes each match a scan of the whole
/// list: 10 × 35,000 comparisons a mount.
#[test]
fn a_call_site_s_props_are_matched_by_lookup() {
    assert_interface_size_does_not_matter("props", 35_000, 5_000, |slots, calls| {
        let slots = slots.max(10);
        let props: Vec<String> = (slots - 10..slots)
            .map(|k| format!("s{k}: \"x\""))
            .collect();
        let components = vec![
            component(
                "V",
                &format!("component V {{ {}}}", defaulted(slots)),
                "layout V { Box }",
            ),
            holder(&format!("V ( {} )", props.join(", ")), calls),
        ];
        let started = Instant::now();
        let out = resolve(components, consumer("W"));
        assert!(out.is_ok(), "{out:?}");
        started.elapsed()
    });
}

/// 4,000 call sites each write ten bare `one-of` words, `t0: loud` …
/// `t9: loud`, to a component that declares `slots` other slots before
/// them. Whether `loud` is a declared value was a scan of the slot list
/// per word, after copying the list out of the cache: 40,000 scans of
/// 35,000 slots. `V` also requires a slot no call site binds, so the
/// resolution stops after the scope check and no mount runs: the time is
/// the check's.
#[test]
fn a_bare_word_is_checked_against_one_of_values_by_lookup() {
    let tones: String = (0..10)
        .map(|k| format!("slot t{k} : one-of loud calm ; "))
        .collect();
    let words: Vec<String> = (0..10).map(|k| format!("t{k}: loud")).collect();
    let call = format!("V ( {} )", words.join(", "));
    assert_interface_size_does_not_matter("one-of", 35_000, 4_000, |slots, calls| {
        let components = vec![
            component(
                "V",
                &format!(
                    "component V {{ {}{tones}slot need : text ; }}",
                    defaulted(slots)
                ),
                "layout V { Box }",
            ),
            holder(&call, calls),
        ];
        let started = Instant::now();
        let error = resolve(components, consumer("W")).expect_err("`need` is never bound");
        let elapsed = started.elapsed();
        assert!(
            format!("{error}").contains("`need`"),
            "the walk reports the unbound slot: {error}"
        );
        elapsed
    });
}

// ---------------------------------------------------------------------------
// Cutting the defaults down changes nothing
// ---------------------------------------------------------------------------

fn first_text(node: &LayoutNode) -> Vec<LayoutPropValue> {
    let mut out = Vec::new();
    fn walk(node: &LayoutNode, out: &mut Vec<LayoutPropValue>) {
        if node.tag == "Text" {
            out.extend(node.props.iter().map(|prop| prop.value.clone()));
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    walk(node, &mut out);
    out
}

/// A default reaches every place the layout reads it: as a prop's
/// `slot:` value, inside an expression by its kebab name, by its camelCase
/// spelling, and as a bare name. Defaults the layout never names are not
/// needed. The output is pinned to what binding every default produced.
#[test]
fn every_default_the_layout_reads_is_still_bound() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let components = vec![component(
        "V",
        "component V { slot the-title : text = \"Inbox\" ; slot count : number = 3 ; \
         slot unused : text = \"never\" ; slot flag : bool = true ; \
         slot sub-title : text = \"Later\" ; }",
        "layout V { Column { Text ( content: slot: the-title ) \
         Text ( content: ( slot: count > 1 ) ) Text ( content: ( theTitle == \"x\" ) ) \
         Text ( content: ( flag && slot: flag ) ) Text ( content: ( subTitle == \"y\" ) ) } }",
    )];
    let out = resolve(components, consumer("V")).expect("resolves");
    // Exactly what binding every default gave before #22374: the defaults
    // the layout reads are substituted, by either spelling, and folded.
    // `sub-title` is read only by its camelCase spelling. (`slot :` left
    // before a substituted value is #22367.)
    assert_eq!(
        first_text(&out.root),
        vec![
            LayoutPropValue::String("Inbox".into()),
            LayoutPropValue::Expr("( slot : 3 > 1 )".into()),
            LayoutPropValue::Keyword("false".into()),
            LayoutPropValue::Expr("( slot : true )".into()),
            LayoutPropValue::Keyword("false".into()),
        ]
    );
    assert!(!format!("{:?}", out.root).contains("never"));
}

/// A call-site binding still wins over a default, and a `one-of` value
/// still reaches an enum position as a keyword.
#[test]
fn a_call_site_binding_wins_and_one_of_values_stay_keywords() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let components = vec![component(
        "V",
        "component V { slot label : text = \"default\" ; slot d : one-of ltr rtl ; }",
        "layout V { HostTable ( dir: slot: d ) { Text ( content: slot: label ) } }",
    )];
    let out = resolve(components, consumer("V ( label: \"bound\", d: rtl )")).expect("resolves");
    assert_eq!(
        out.root.props[0].value,
        LayoutPropValue::Keyword("rtl".into())
    );
    assert_eq!(
        first_text(&out.root),
        vec![LayoutPropValue::String("bound".into())]
    );
}

/// A string that is not one of a `one-of` slot's values is not a literal:
/// it reaches an enum position as the string it is, as before #22374.
#[test]
fn a_string_outside_the_one_of_values_stays_a_string() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let components = vec![component(
        "V",
        "component V { slot d : one-of ltr rtl ; }",
        "layout V { HostTable ( dir: slot: d ) }",
    )];
    let out = resolve(components, consumer("V ( d: \"sideways\" )")).expect("resolves");
    assert_eq!(
        out.root.props[0].value,
        LayoutPropValue::String("sideways".into())
    );
}
