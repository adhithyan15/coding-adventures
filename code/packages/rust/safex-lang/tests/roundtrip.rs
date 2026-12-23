//! The two laws the source generators check.

mod support;

use safex_lang::{compile, parse, print, Code, Options, Parameters, SourceLimits};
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

/// A small step that usually passes the language rules, so that lowering and
/// the VM see it: few names (they collide), counts of 0, 1 and 2, and the
/// constructs that copy or drop their parts.
fn plausible(rng: &mut support::Rng, depth: usize) -> String {
    let leaf = [
        "\"a\"",
        "digit",
        "letters",
        "\",\"",
        "the text of p",
        "line break",
    ];
    if depth > 3 || rng.chance(30) {
        return (*rng.pick(&leaf)).to_owned();
    }
    let count = *rng.pick(&[
        "exactly 0",
        "exactly 1",
        "at most 0",
        "at most 1",
        "between 0 and 2",
        "exactly 2",
        "any number",
    ]);
    let name = *rng.pick(&["x", "y"]);
    let a = plausible(rng, depth + 1);
    match rng.below(10) {
        0 => format!("capture {name}: {a}"),
        1 => format!("{count} of {a}"),
        2 => format!("{count} of {a}, separated by {}", plausible(rng, depth + 1)),
        3 => format!("({a}, {})", plausible(rng, depth + 1)),
        4 => format!("optionally wrapped in \"<\" and \">\": {a}"),
        5 => format!("optional {a}"),
        6 => format!("(either {} or ({a}))", rng.pick(&leaf[..4])),
        7 => format!("{a} as a whole word"),
        8 => format!("before {a}"),
        _ => format!("{a}, repeated, separated by {}", plausible(rng, depth + 1)),
    }
}

#[test]
fn no_plausible_source_reaches_an_internal_error() {
    let mut accepted = 0;
    for seed in 0..WRITTEN {
        let mut rng = support::Rng::new(seed);
        let steps: Vec<String> = (0..1 + rng.below(3))
            .map(|_| plausible(&mut rng, 0))
            .collect();
        let source = format!(
            "parameter p\npattern q:\n    whole text\n    {}\n",
            steps.join("\n    ")
        );
        let parameters: Parameters = [("p".to_owned(), "v".to_owned())].into();
        match compile(&source, None, &parameters, &Options::default()) {
            Ok(_) => accepted += 1,
            Err(e) => assert!(
                !e.codes().contains(&safex_lang::Code::Internal),
                "seed {seed}: {e}\n{source}"
            ),
        }
    }
    println!("plausible sources: {accepted} of {WRITTEN} accepted");
    assert!(accepted > WRITTEN / 10, "{accepted}");
}

/// `explain` says "none found" about a pattern only when nothing about it was
/// left out: not deferred, not over budget, not with warnings off.
#[test]
fn explain_never_calls_an_unfinished_pattern_clean() {
    let (mut clean, mut unfinished) = (0, 0);
    for seed in 0..WRITTEN / 4 {
        let mut rng = support::Rng::new(seed);
        let mut source = "parameter p\n".to_owned();
        // Sometimes two patterns, sometimes with one name.
        for _ in 0..1 + rng.below(2) {
            let name = if rng.chance(50) { "q" } else { "r" };
            source.push_str(&format!(
                "pattern {name}:\n    whole text\n    {}\n",
                plausible(&mut rng, 0)
            ));
        }
        let parameters: Parameters = if rng.chance(50) {
            [("p".to_owned(), "v".to_owned())].into()
        } else {
            Parameters::new()
        };
        let mut options = Options::default();
        if rng.chance(30) {
            options.vm.max_ambiguity_check_steps = 1 + rng.below(200) as u64;
        }
        options.warnings = !rng.chance(10);
        let Ok(out) = safex_lang::explain(&source, &parameters, &options) else {
            continue;
        };
        let refused_file = out.contains("patterns are named");
        for block in out.split("\npattern ") {
            let says_clean = block.contains("none found");
            let left_out = block.contains("NOT ANALYSED") || block.contains("deferred");
            assert!(
                !(says_clean && (left_out || refused_file)),
                "seed {seed}:\n{source}\n{out}"
            );
            clean += usize::from(says_clean);
            unfinished += usize::from(left_out);
        }
    }
    println!("{clean} clean, {unfinished} unfinished");
    assert!(clean > 100 && unfinished > 100, "{clean} {unfinished}");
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
    // Lists the front end refuses because they split two ways. The IR has no
    // separated list, so the VM cannot be asked (`tests/separated_law.rs`
    // judges that verdict against brute force).
    let mut split = 0;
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
            (Err(ours), Ok(_))
                if ours.0[0].code == Code::AmbiguousSeparator
                    && ours.0[0].message.starts_with("this separated list") =>
            {
                eprintln!(
                    "SPLIT {seed}: {}\n{source}END",
                    ours.0[0].help.clone().unwrap()
                );
                split += 1;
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
    if split > 0 {
        println!("{split} of {cases} refused as a list that splits two ways");
    }
    assert!(split * 20 < cases, "{split}");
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
