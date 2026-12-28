//! SAFEX20 §7.5, lists written out by hand: a list that splits two ways is
//! refused however its separator and item fall into steps.
//!
//! Each case is paired with the same list written with `separated by` (or with
//! its one-item form), which is the control: it is refused, so the written-out
//! form must be too.

use safex_lang::{compile, Code, Diagnostic, Diagnostics, Options, Parameters};

fn built(body: &str) -> Result<safex_lang::CompiledPattern, Diagnostics> {
    let source = format!("pattern p:\n    whole text\n    {body}\n");
    compile(&source, None, &Parameters::new(), &Options::default())
}

fn refusal(body: &str) -> Diagnostic {
    let Err(Diagnostics(found)) = built(body) else {
        panic!("accepted, but it splits two ways: {body}");
    };
    assert_eq!(found[0].code, Code::AmbiguousSeparator, "{body}: {found:?}");
    found[0].clone()
}

/// A terminator after the last item, with a separator of more than one step:
/// the terminator used to be read as the longer "item".
#[test]
fn a_trailing_terminator_does_not_hide_the_list() {
    refusal("(either \"[x | y]\" or \"[z]\"), repeated, separated by (\" \", \"|\", \" \")");
    for body in [
        "(either \"[x | y]\" or \"[z]\"), any number of (\" \", \"|\", \" \", \
         (either \"[x | y]\" or \"[z]\")), \" \", \"|\"",
        "(either \"a, b\" or \"c\"), any number of (\",\", \" \", (either \"a, b\" or \"c\")), \
         \",\", \" \"",
        "(either \"x,y\" or \"z\"), any number of (optional \" \", \",\", optional \" \", \
         (either \"x,y\" or \"z\")), optional \" \", \",\"",
    ] {
        refusal(body);
    }
}

/// The mirror form with a separator written in front of it.
#[test]
fn a_leading_separator_does_not_hide_the_list() {
    let x = "(either \"a, b\" or \"c\")";
    refusal(&format!(
        "{x}, repeated, separated by (\",\", optional \" \")"
    ));
    refusal(&format!(
        "\",\", optional \" \", any number of ({x}, \",\", optional \" \"), {x}"
    ));
}

/// Two items written out before the repetition: "at least two".
#[test]
fn a_second_written_copy_does_not_hide_the_list() {
    let x = "(at least 1 of (letter or \" \"))";
    refusal(&format!(
        "{x}, repeated, separated by (\",\", optional \" \")"
    ));
    refusal(&format!(
        "{x}, \",\", optional \" \", {x}, any number of (\",\", optional \" \", {x})"
    ));
}

/// The longest shared run takes `optional " "` out of the separator and into
/// the item, so every split of the body is judged.
#[test]
fn an_optional_part_of_the_separator_is_not_read_only_as_item() {
    let x = "(optional \" \", \"x\")";
    refusal(&format!(
        "{x}, repeated, separated by (\"-\", optional \" \")"
    ));
    refusal(&format!(
        "\"-\", optional \" \", {x}, any number of (\"-\", optional \" \", {x})"
    ));
}

/// What the diagnostic calls the item and the separator are what they are,
/// also when the refusal comes from reading the list the other way round:
/// `"b", any number of ("b,", "b"), "b,"` is a list of `"b"` that splits one
/// way, and the same text is a list of `"b,"` between `"b"`, which does not.
#[test]
fn the_diagnostic_names_the_item_as_the_item() {
    let (item, separator) = ("\"b\"", "\"b,\"");
    built(&format!("{item}, repeated, separated by {separator}")).expect("splits one way");
    for body in [
        format!("{item}, any number of ({separator}, {item}), {separator}"),
        format!("{separator}, any number of ({item}, {separator}), {item}"),
    ] {
        let source = format!("pattern p:\n    whole text\n    {body}\n");
        let found = refusal(&body);
        assert!(found.message.contains("can also be"), "{}", found.message);
        for (span, label) in &found.related {
            let text = &source[span.start..span.end];
            match label.as_str() {
                "the item" => assert_eq!(text, item, "{body}"),
                "the separator" => assert_eq!(text, separator, "{body}"),
                _ => assert!(label.starts_with("read the other way"), "{label}"),
            }
        }
    }
}

/// A run between two fixed ends is not a list. A DNS label is a letter or
/// digit, then perhaps up to 61 letters, digits and hyphens ending in a
/// letter or digit: the run in the middle may be nothing, and it may be more
/// of what stands at the ends, so there is nothing to split at. Every text
/// has one reading.
#[test]
fn a_run_between_fixed_ends_is_not_a_list() {
    let end = "ascii letter or digit";
    let run = "(ascii letter or digit or \"-\")";
    for count in ["between 0 and 61 of", "at most 61 of", "any number of"] {
        let label = format!("{end}, optional ({count} {run}, {end})");
        if let Err(Diagnostics(found)) = built(&label) {
            panic!("{label}: {found:?}");
        }
    }
    // The same written before the end, and a list of such labels.
    for body in [
        "optional (ascii letter, any number of digit), ascii letter",
        "(ascii letter, optional (between 0 and 9 of (letter or digit), letter)), \
         any number of (\".\", letter, optional (between 0 and 9 of (letter or digit), letter))",
    ] {
        if let Err(Diagnostics(found)) = built(body) {
            panic!("{body}: {found:?}");
        }
    }
}

/// The controls: the middle must be able to be nothing, and must be able to
/// be the ends themselves. Otherwise it is judged as a separator.
#[test]
fn a_middle_that_can_part_two_items_is_still_judged() {
    // It cannot be nothing.
    refusal("digit, optional (between 1 and 9 of (letter or digit), digit)");
    // It does not hold everything an end may be: "-" or a letter or digit.
    refusal(
        "(letter or \"-\"), optional (between 0 and 9 of (letter or \",\"), \
         (letter or \"-\"))",
    );
}

/// The check first ignores every look-around, which can only find more
/// splits; a list that is safe **because** of one is then searched as written.
/// Here `not before "a"` means the longer item can never be read.
#[test]
fn a_list_made_safe_by_a_look_around_is_searched_as_written() {
    let body = "(either \"a\" or (not before \"a\", \"a,a\")), repeated, separated by \",\"";
    if let Err(Diagnostics(found)) = built(body) {
        panic!("{body}: {found:?}");
    }
    refusal("(either \"a\" or (not before \"b\", \"a,a\")), repeated, separated by \",\"");
}

/// The filling-run exemption is for two items at most. Unbounded, the middle
/// items move: `0000` is "0", "0", "0" or "0", "000".
#[test]
fn a_filling_run_between_any_number_of_items_is_judged() {
    let tail = "any number of (letter or \",\"), \",\"";
    let dotted = "at most 9 of (letter or \"-\" or \".\"), \".\"";
    let semi = "any number of (letter or \";\"), \";\"";
    for body in [
        "digit, any number of (between 0 and 3 of (digit or \",\"), digit)".to_owned(),
        "\"a\", \",\", any number of (at most 3 of (\"a\" or \",\"), \"a\", \",\")".to_owned(),
        format!("{dotted}, any number of ({dotted})"),
        format!("{tail}, any number of ({tail})"),
        format!("\"[\", {semi}, any number of ({semi}), \"]\""),
        format!("capture v: ({tail}, any number of ({tail}))"),
    ] {
        refusal(&body);
    }
    // The same list, declared.
    refusal("digit, repeated, separated by between 0 and 3 of (digit or \",\")");
    // Two rounds written one after the other are three items.
    refusal(
        "digit, optional (between 0 and 3 of (digit or \",\"), digit), \
         optional (between 0 and 3 of (digit or \",\"), digit)",
    );
    // And a terminator, or a leading separator, that is the run can hold the
    // second item itself.
    let run = "at most 3 of (\"a\" or \",\")";
    refusal(&format!("\"a\", optional ({run}, \"a\"), {run}"));
    refusal(&format!("{run}, \"a\", optional ({run}, \"a\")"));
}

/// What the exemption still accepts: `X, optional (S, X)` and no more, as in
/// a DNS label.
///
/// `"a", optional (at most 3 of ("a" or ","), "a")` can be "cut" at the run,
/// since the run may be `a`. It does **not** read two ways: there are at most
/// two items, each of a fixed length (the item of a filling run is sets and
/// literals only), so one is at the start of the text and the other at its
/// end. That is the whole of the question for a separator that may be nothing.
#[test]
fn a_filling_run_between_two_items_has_one_reading() {
    let run = "at most 3 of (\"a\" or \",\")";
    for body in [
        format!("\"a\", optional ({run}, \"a\")"),
        format!("optional (\"a\", {run}), \"a\""),
        format!("\"x\", \"a\", optional ({run}, \"a\"), \"x\""),
    ] {
        if let Err(Diagnostics(found)) = built(&body) {
            panic!("{body}: {found:?}");
        }
    }
}

/// One language written with its repetition in different places gets one
/// verdict.
#[test]
fn regrouping_a_list_does_not_hide_it() {
    for body in [
        // `(a,,)+`: "a," between ",".
        "\"a\", \",\", any number of (\",\", \"a\", \",\"), \",\"",
        "\"a\", \",\", \",\", any number of (\"a\", \",\", \",\")",
        "any number of (\"a\", \",\", \",\"), \"a\", \",\", \",\"",
        "(\"a\", \",\"), repeated, separated by \",\"",
        "\"a\", \",\", optional \" \", \",\", any number of (\"a\", \",\", optional \" \", \",\")",
    ] {
        refusal(body);
    }
    // The body started inside the item: `(ab,)` of a list of "ab" by ",".
    let (x, s) = ("(\"a\", either \",\" or \"b\")", "\",\"");
    refusal(&format!("{x}, repeated, separated by {s}"));
    refusal(&format!(
        "\"a\", any number of (either \",\" or \"b\", {s}, \"a\"), either \",\" or \"b\""
    ));
    // Controls: terminated, and safe however it is grouped.
    for body in [
        "\"a\", \",\", optional \" \", any number of (\"a\", \",\", optional \" \")",
        "digits, \";\", any number of (digits, \";\")",
        "any number of (digits, \";\"), digits, \";\"",
    ] {
        if let Err(Diagnostics(found)) = built(body) {
            panic!("{body}: {found:?}");
        }
    }
}

/// Repetitions of one body standing together are counted as one list, with
/// nothing before the first of them.
#[test]
fn repetitions_standing_together_are_judged() {
    let round = "any number of (\"a\", \",\")";
    for body in [
        format!("{round}, {round}"),
        format!("{round}, {round}, \"a\""),
        format!("{round}, {round}, {round}"),
    ] {
        // Refused or not, the check ends.
        let _ = built(&body);
    }
    refusal("any number of (\"a,\", \",\"), any number of (\"a,\", \",\"), \"a,\"");
}

/// Several copies of a DNS-like label over `letter`, which is hundreds of
/// ranges, joined by a mark. The check that a run fills its item searches the
/// run's ranges by halves and is charged for that; charged for a look at every
/// range, three copies ran out of the default budget.
#[test]
fn several_labels_over_a_large_set_compile_within_the_budget() {
    let label = "letter, optional (between 0 and 5 of (letter or \"-\"), letter)";
    for copies in [3, 4] {
        let body = vec![label; copies].join(", \"/\", ");
        if let Err(Diagnostics(found)) = built(&body) {
            panic!("{copies} copies: {found:?}");
        }
    }
}
