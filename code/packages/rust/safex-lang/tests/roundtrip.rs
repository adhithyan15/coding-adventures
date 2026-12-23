//! The two laws the source generators check.

mod support;

use safex_lang::{compile, parse, print, Options, Parameters, SourceLimits};
use safex_vm::{CheckedPattern, Limits};
use support::meaning::{self, ScopeG, Smith};
use support::Writer;

/// Cases per law.
const WRITTEN: u64 = 12_000;
const MEANT: u64 = 12_000;

fn limits() -> SourceLimits {
    SourceLimits::default()
}

#[test]
fn parse_of_print_is_the_same_tree() {
    let mut bytes = 0_usize;
    for seed in 0..WRITTEN {
        let tree = Writer::new(seed).file();
        let source = print::file(&tree);
        bytes += source.len();
        let back =
            parse(&source, &limits()).unwrap_or_else(|e| panic!("seed {seed}: {e}\n{source}"));
        assert_eq!(
            back,
            tree,
            "seed {seed}:\n{source}\nreprinted:\n{}",
            print::file(&back)
        );
    }
    println!("round trip: {WRITTEN} trees, {bytes} bytes of source");
}

/// Any writable tree, sensible or not, compiles or is refused with a reason.
/// `SFX-INT-001` is a compiler bug, so none may appear.
#[test]
fn no_source_reaches_an_internal_error() {
    let options = Options::default();
    let mut outcomes = std::collections::BTreeMap::new();
    for seed in 0..WRITTEN {
        let tree = Writer::new(seed).file();
        let source = print::file(&tree);
        let parameters: Parameters = tree
            .parameters
            .iter()
            .map(|p| (p.text.clone(), "v".to_owned()))
            .collect();
        for pattern in &tree.patterns {
            let file = parse(&source, &limits()).expect("parses");
            let parsed = file.patterns.iter().find(|p| p.name == pattern.name);
            let result = safex_lang::compile_pattern(
                parsed.expect("present"),
                &file.parameters,
                &parameters,
                &options,
            );
            let codes = result.map_or_else(|e| e.codes(), |_| Vec::new());
            assert!(
                !codes.contains(&safex_lang::Code::Internal),
                "seed {seed}:\n{source}"
            );
            *outcomes
                .entry(codes.first().map_or("accepted", |c| c.as_str()))
                .or_insert(0) += 1;
        }
    }
    println!("generated trees compiled: {outcomes:?}");
}

/// Negative control: a printer that loses a construct must be caught.
#[test]
fn the_round_trip_can_fail() {
    let mut differed = 0;
    for seed in 0..200 {
        let tree = Writer::new(seed).file();
        let broken = print::file(&tree).replace("optional ", "");
        if parse(&broken, &limits()).ok().as_ref() != Some(&tree) {
            differed += 1;
        }
    }
    assert!(differed > 20, "{differed}");
}

fn inputs(smith: &mut Smith) -> Vec<String> {
    const PIECES: &[&str] = &[
        "a", "b", "A", "1", "2", "-", " ", ",", ";", "é", "\n", "\r", "_",
    ];
    (0..24)
        .map(|i| {
            (0..i % 8)
                .map(|_| *smith.rng.pick(PIECES))
                .collect::<String>()
        })
        .collect()
}

/// What a match looked like, captures by name.
fn observed(p: &CheckedPattern, text: &str) -> String {
    let found = p.find(text).map(|m| {
        m.map(|m| {
            let mut captures: Vec<_> = p.capture_names().iter().zip(&m.captures).collect();
            captures.sort_by_key(|c| c.0.clone());
            format!("{:?} {captures:?}", m.span)
        })
    });
    format!("{found:?} {:?}", p.is_match(text))
}

/// Source → IR behaves as the hand-built IR does. `change` lets the negative
/// control break one side.
fn compare(cases: u64, change: impl Fn(&mut safex_vm::Pattern)) -> (u64, u64, u64, u64) {
    let options = Options {
        warnings: false,
        ..Options::default()
    };
    let (mut accepted, mut refused, mut inputs_run, mut differences) = (0, 0, 0, 0);
    for seed in 0..cases {
        let mut smith = Smith::new(seed);
        let steps = smith.steps();
        let scope =
            *smith
                .rng
                .pick(&[ScopeG::Whole, ScopeG::Start, ScopeG::Anywhere, ScopeG::Line]);
        let source = meaning::source(scope, &steps);
        let mut ir = meaning::ir(scope, &steps);
        change(&mut ir);
        let ours = compile(&source, None, &Parameters::new(), &options);
        let theirs = CheckedPattern::compile(&ir, Limits::default());
        match (ours, theirs) {
            (Ok(ours), Ok(theirs)) => {
                accepted += 1;
                for text in inputs(&mut smith) {
                    inputs_run += 1;
                    let (a, b) = (observed(&ours.checked, &text), observed(&theirs, &text));
                    if a != b {
                        if differences < 3 {
                            println!("seed {seed}: on {text:?}: {a} against {b}\n{source}");
                        }
                        differences += 1;
                        break;
                    }
                }
            }
            (Err(ours), Err(theirs)) => {
                refused += 1;
                let code = ours.0[0].code.as_str();
                let their = theirs.id.as_str();
                // The front end renames a separator ambiguity.
                if !(code.starts_with(their) || code == "SFX-AMBIG-004") {
                    if differences < 3 {
                        println!("seed {seed}: {code} against {their}\n{source}");
                    }
                    differences += 1;
                }
            }
            (ours, theirs) => {
                differences += 1;
                if differences < 8 {
                    println!(
                        "seed {seed}: {:?} against {:?}\n{source}",
                        ours.map(|_| "accepted"),
                        theirs.map(|_| "accepted")
                    );
                }
            }
        }
    }
    (accepted, refused, inputs_run, differences)
}

#[test]
fn source_behaves_as_hand_built_ir() {
    let (accepted, refused, inputs, differences) = compare(MEANT, |_| {});
    println!(
        "source against IR: {MEANT} cases, {accepted} accepted by both, {refused} refused by \
         both, {inputs} inputs compared, {differences} differences"
    );
    assert_eq!(differences, 0);
    assert!(accepted > MEANT / 3, "{accepted}");
    assert!(refused > 0);
}

/// Negative control: an IR with every extent changed to a search must differ.
#[test]
fn the_behaviour_comparison_can_fail() {
    let (.., differences) = compare(300, |p| p.extent = safex_vm::Extent::Search);
    assert!(differences > 20, "{differences}");
}
