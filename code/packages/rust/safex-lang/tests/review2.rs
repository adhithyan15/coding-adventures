//! Regression tests for the second security review: `explain` must never call
//! a pattern clean unless all of it was analysed, the language rules must not
//! be quadratic, and one pattern must not use up the whole file's budget.

use safex_lang::{compile, explain, Options, Parameters, SourceLimits, MAX_TOKENS_CEILING};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

/// A meter of work that does not depend on the clock: every byte the running
/// test asks the allocator for. The language rules have no step counter, and
/// copying a set shows here however fast the machine is.
struct Meter;

// SAFETY: every call is passed to the system allocator unchanged; the counter
// is a plain thread-local integer and allocates nothing.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|asked| asked.set(asked.get() + layout.size() as u64));
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        System.dealloc(pointer, layout);
    }
}

#[global_allocator]
static METER: Meter = Meter;

const H: &str = "pattern p:\n    whole text\n    ";

fn explained(source: &str, values: &[(&str, &str)], options: &Options) -> String {
    let values: Parameters = values
        .iter()
        .map(|&(a, b)| (a.to_owned(), b.to_owned()))
        .collect();
    explain(source, &values, options).expect("parses")
}

/// The part of `explain`'s output about the pattern `name`.
fn about<'a>(out: &'a str, name: &str) -> &'a str {
    let at = out.find(&format!("pattern {name} (")).expect("listed");
    let rest = &out[at..];
    rest[1..]
        .find("\npattern ")
        .map_or(rest, |end| &rest[..end + 1])
}

fn assert_unfinished(out: &str) {
    assert!(out.contains("NOT ANALYSED"), "{out}");
    assert!(!out.contains("none found"), "{out}");
}

// ---- LOW-1 ----------------------------------------------------------------

#[test]
fn low1_a_deferred_pattern_is_not_called_clean() {
    let source = "parameter v\npattern p:\n    whole text\n    any number of letter\n    \
                  any number of letter\n    the text of v\n";
    let out = explained(source, &[], &Options::default());
    assert!(out.contains("deferred"), "{out}");
    assert!(
        out.contains("issues: none from the language rules; NOT ANALYSED:"),
        "{out}"
    );
    assert_unfinished(&out);
}

#[test]
fn low1_a_pattern_waits_only_for_the_parameters_it_uses() {
    let source = "parameter v\nparameter w\n\
                  pattern plain:\n    whole text\n    digit\n\
                  pattern uses_v:\n    whole text\n    the text of v\n\
                  pattern uses_w:\n    whole text\n    the text of w\n";
    let out = explained(source, &[("v", "x")], &Options::default());
    for done in ["plain", "uses_v"] {
        let block = about(&out, done);
        assert!(block.contains("issues: none found"), "{block}");
        assert!(!block.contains("deferred"), "{block}");
    }
    assert_unfinished(about(&out, "uses_w"));
}

#[test]
fn low1_a_refused_file_has_no_clean_pattern() {
    let twice = format!("{H}digit\n{H}digit\n");
    let out = explained(&twice, &[], &Options::default());
    assert!(out.contains("two patterns are named"), "{out}");
    assert!(!out.contains("none found"), "{out}");
    let unknown = explained(&format!("{H}digit\n"), &[("q", "x")], &Options::default());
    assert!(!unknown.contains("none found"), "{unknown}");
}

#[test]
fn low1_an_unfinished_analysis_says_so() {
    let compare = format!("{H}capture q: \"a\", the same text as q\n");
    let mut small = Options::default();
    small.vm.max_ambiguity_check_steps = 1;
    // The budget runs out inside SFX-PRIM-006.
    let out = explained(&compare, &[], &small);
    assert!(out.contains("SFX-PRIM-006"), "{out}");
    assert_unfinished(&out);
    // A comparison whose prefix cannot be checked at all.
    let hidden = format!(
        "{H}exactly 2 of (any number of \"a\", any number of \"a\"), capture q: \"b\", \
         the same text as q\n"
    );
    assert_unfinished(&explained(&hidden, &[], &Options::default()));
    // The main check runs out.
    let plain = format!("{H}digits, \"-\", letters\n");
    assert_unfinished(&explained(&plain, &[], &small));
    // Warnings switched off were not looked for.
    let quiet = Options {
        warnings: false,
        ..Options::default()
    };
    assert_unfinished(&explained(&plain, &[], &quiet));
    // Negative control: the same pattern, fully analysed.
    assert!(explained(&plain, &[], &Options::default()).contains("issues: none found"));
}

// ---- LOW-2 ----------------------------------------------------------------

/// What one byte of source may make `compile` allocate, over the whole call.
/// The shapes below take about 2,000; with the set of captures copied at
/// every branch the first takes more than 20,000.
const PER_SOURCE_BYTE: u64 = 4_000;

/// Thousands of captures followed by thousands of branches, at the token
/// ceiling. Copying the set of captures at every branch made this take over
/// ten seconds.
#[test]
fn low2_many_captures_and_branches_are_checked_quickly() {
    let captures: Vec<String> = (0..6_400).map(|i| format!("capture c{i}: \"a\"")).collect();
    let either = vec!["\"a\""; 16_000].join(" or ");
    let many_optional = vec!["optional \"a\""; 4_000].join(", ");
    let options = Options {
        source: SourceLimits {
            max_source_bytes: 1 << 20,
            max_tokens: MAX_TOKENS_CEILING,
            ..SourceLimits::default()
        },
        ..Options::default()
    };
    let sources = [
        format!("{H}{}\n    either {either}\n", captures.join(", ")),
        format!("{H}{}, {many_optional}\n", captures.join(", ")),
        // Thousands of branches ending in `text up to`, each looking at the
        // same long list that follows them all.
        format!(
            "{H}either:\n        text up to \"x\"\n{}    one of {}\n",
            "    or:\n        text up to \"x\"\n".repeat(3_000),
            vec!["\"x\""; 10_000].join(", ")
        ),
        // A first branch holding every capture, then thousands of others.
        format!(
            "{H}either ({}) or {}\n",
            captures.join(", "),
            vec!["\"a\""; 16_000].join(" or ")
        ),
    ];
    let mut most = 0;
    for source in sources {
        let before = ASKED.with(Cell::get);
        let started = std::time::Instant::now();
        let result = compile(&source, None, &Parameters::new(), &options);
        // The time is shown and not judged: a loaded machine is not a defect.
        let took = started.elapsed();
        let asked = ASKED.with(Cell::get) - before;
        println!(
            "{} bytes: {took:.2?}, {asked} bytes allocated, {:?}",
            source.len(),
            result.err().map(|e| e.codes())
        );
        most = most.max(asked / source.len() as u64);
    }
    assert!(
        most < PER_SOURCE_BYTE,
        "{most} bytes allocated per byte of source"
    );
}

/// The captures that are surely present are the same as before the change.
#[test]
fn low2_presence_is_still_tracked_through_every_shape() {
    let absent = |body: &str| {
        compile(
            &format!("{H}{body}\n"),
            None,
            &Parameters::new(),
            &Options::default(),
        )
        .err()
        .is_some_and(|e| e.codes().iter().any(|c| c.as_str() == "SFX-PRIM-008"))
    };
    let same = "the same text as q";
    for missing in [
        format!("optional capture q: \"a\", {same}"),
        format!("any number of \",\", optional (capture q: \"a\"), {same}"),
        format!("either (capture q: \"a\") or \"b\", {same}"),
        format!("either \"b\" or (capture q: \"a\"), {same}"),
        format!("optional (either (capture q: \"a\") or (capture r: \"b\")), {same}"),
    ] {
        assert!(absent(&missing), "{missing}");
    }
    for present in [
        format!("capture q: \"a\", optional \"b\", {same}"),
        format!("(capture q: \"a\"), either \"b\" or \"c\", {same}"),
    ] {
        assert!(!absent(&present), "{present}");
    }
}

// ---- explain's budget ------------------------------------------------------

/// A pattern with two hundred comparisons is refused after eight of them, so
/// it may only be charged for eight.
#[test]
fn budget_one_pattern_cannot_starve_the_others() {
    let small = "digits, \"-\", letters";
    let needed = (1..2_000)
        .map(|i| i * 8)
        .find(|&steps| {
            let mut options = Options {
                warnings: false,
                ..Options::default()
            };
            options.vm.max_ambiguity_check_steps = steps;
            compile(&format!("{H}{small}\n"), None, &Parameters::new(), &options).is_ok()
        })
        .expect("some budget is enough");
    let greedy: Vec<String> = (0..200)
        .map(|i| format!("capture q{i}: \"a\", the same text as q{i}"))
        .collect();
    let source = format!(
        "pattern greedy:\n    whole text\n    {}\npattern modest:\n    whole text\n    {small}\n",
        greedy.join(", ")
    );
    let mut options = Options::default();
    // Twelve runs are due: 2 + 8 for the greedy pattern, 2 for the modest one.
    options.explain.max_ambiguity_check_steps = needed * 14;
    let out = explained(&source, &[], &options);
    let modest = about(&out, "modest");
    assert!(modest.contains("cost: linear"), "{needed}: {modest}");
}

// ---- LOW-3 ----------------------------------------------------------------

/// Each lowering charge has a shape that it, and not another limit, stops.
/// Peak memory alone cannot show that one charge is gone, because the others
/// stand behind it.
#[test]
fn low3_each_charge_is_the_one_that_stops_its_shape() {
    let separated = |x: &str| {
        format!(
            "{H}{}{x}{}\n",
            "(".repeat(8),
            ", repeated, separated by \",\")".repeat(8)
        )
    };
    let costly = format!(
        "\"a\"{} except letter or \"a\"",
        " except letter or letter".repeat(1_000)
    );
    for (shape, why) in [
        (separated("letter"), "too many character ranges"),
        (
            separated(&format!("\"{}\"", "a".repeat(60_000))),
            "too much literal text",
        ),
        (separated(&costly), "too much set arithmetic"),
    ] {
        let Err(e) = compile(&shape, None, &Parameters::new(), &Options::default()) else {
            panic!("accepted: {why}");
        };
        assert!(e.0[0].message.contains(why), "{why}: {}", e.0[0].message);
    }
}
