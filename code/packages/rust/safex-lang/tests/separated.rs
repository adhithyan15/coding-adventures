//! SAFEX20 §7.5: a separated list splits one way only, or it is refused.
//!
//! A list `X (S X)…` is **split-ambiguous** when some list text can be cut
//! into items in two ways: the way the list reads it, and a second reading of
//! the list, or a cut at a text matching `S` that reaches into an item. A
//! consumer that splits at `S` takes the second cut, and is fed an item the
//! list never held (CWE-436, CWE-20).

use safex_lang::{compile, Code, Diagnostics, Options, Parameters};

fn built(body: &str) -> Result<safex_lang::CompiledPattern, Diagnostics> {
    let source = format!("pattern p:\n    whole text\n    {body}\n");
    compile(&source, None, &Parameters::new(), &Options::default())
}

/// The one refusal of `body`, and the two splits its help shows.
fn split_refusal(body: &str) -> (String, Vec<String>, Vec<String>) {
    let Err(Diagnostics(found)) = built(body) else {
        panic!("{body}: accepted");
    };
    let d = &found[0];
    assert_eq!(d.code, Code::AmbiguousSeparator, "{body}: {found:?}");
    let help = d.help.clone().expect("a witness");
    let lines: Vec<&str> = help.lines().collect();
    assert_eq!(lines.len(), 3, "{help}");
    let text = lines[0]
        .split_once("the text ")
        .expect("the text")
        .1
        .trim_end_matches(" splits two ways:")
        .to_owned();
    let pieces = |line: &str| -> Vec<String> {
        line.split_once(": ")
            .expect("a split")
            .1
            .split(" | ")
            .map(str::to_owned)
            .collect()
    };
    let (one, two) = (pieces(lines[1]), pieces(lines[2]));
    assert_ne!(one, two, "{help}");
    (text, one, two)
}

/// A MIME-type-like item whose parameter value may be a quoted string.
const MIME: &str = "(letters, \"/\", letters, \
     any number of (\";\", letters, \"=\", either letters or \
     (\"\\\"\", any number of (any character except \"\\\"\"), \"\\\"\", \
     not before letter))), repeated, separated by \", \"";

/// A URL-like item whose query may hold a comma.
const URL: &str = "(\"http://\", letters, optional (\"?\", \
     at least 1 of (letter or \"=\" or \",\"))), repeated, separated by \",\"";

/// A date-like item holding the separator.
const DATE: &str = "(exactly 4 of digit, \"-\", exactly 2 of digit, \"-\", \
     exactly 2 of digit), repeated, separated by \"-\"";

/// A time-like item: its own parts and its offset hold the separator.
const TIME: &str = "(exactly 2 of digit, \":\", exactly 2 of digit, \":\", exactly 2 of digit, \
     optional (\".\", digits), \
     either \"Z\" or ((either \"+\" or \"-\"), exactly 2 of digit, \":\", exactly 2 of digit)), \
     repeated, separated by \":\"";

#[test]
fn a_time_holding_the_separator_is_an_error() {
    let (text, one, two) = split_refusal(TIME);
    assert_eq!(one.len(), 1, "{text}: {one:?}");
    assert!(two.len() >= 3, "{text}: {two:?}");
}

/// The same date item with a look-ahead, which used to stop the warning check
/// and nothing else.
#[test]
fn a_date_with_a_look_ahead_holding_the_separator_is_an_error() {
    let (_, one, two) = split_refusal(
        "(exactly 4 of digit, \"-\", exactly 2 of digit, \"-\", exactly 2 of digit, \
         not before digit), repeated, separated by \"-\"",
    );
    assert_eq!((one.len(), two.len()), (1, 3), "{one:?} {two:?}");
}

#[test]
fn a_quoted_parameter_holding_the_separator_is_an_error() {
    let (text, one, two) = split_refusal(MIME);
    assert!(text.contains(", "), "{text}");
    assert!(one.len() < two.len(), "{one:?} {two:?}");
}

#[test]
fn a_query_holding_the_separator_is_an_error() {
    let (_, one, two) = split_refusal(URL);
    assert!(one.len() < two.len(), "{one:?} {two:?}");
}

#[test]
fn a_date_holding_the_separator_is_an_error() {
    let (_, one, two) = split_refusal(DATE);
    assert_eq!(one.len(), 1, "{one:?}");
    assert_eq!(two.len(), 3, "{two:?}");
}

#[test]
fn lists_that_split_one_way_compile_without_a_warning() {
    for body in [
        "digits, repeated, separated by \",\"",
        "letters, repeated, separated by \" \"",
        "letters, repeated, separated by spaces",
        "letters, repeated, separated by \", \"",
        "letters, repeated, separated by (either \",\" or \", \")",
        "(optional spaces, letters), repeated, separated by \",\"",
        "letters, repeated, separated by (optional spaces, \",\", optional spaces)",
        "rest of line, repeated, separated by line break",
        "(letters as a whole word), repeated, separated by \" \"",
        "(letters, before \",\"), repeated, separated by \",\"",
        "(\"<\", letters, \">\"), repeated, separated by \",\"",
        "exactly 2 of (\"-\" or digit), separated by \",\"",
        "between 1 and 1000 of digits, separated by \".\"",
    ] {
        match built(body) {
            Ok(p) => assert!(p.warnings.is_empty(), "{body}: {:?}", p.warnings),
            Err(e) => panic!("{body}: {e}"),
        }
    }
}

#[test]
fn other_ways_to_split_two_ways_are_errors() {
    for body in [
        // An item ends in the start of the separator.
        "(letters, optional \"-\"), repeated, separated by \"--\"",
        // An item starts in the end of the separator.
        "(optional \"-\", letters), repeated, separated by \"--\"",
        // A separator that can match nothing.
        "letters, repeated, separated by optional \"-\"",
        // Items that can match nothing, two separators.
        "optional \"a\", repeated, separated by (either \",\" or \",,\")",
        // A look-ahead that does not keep the separator out.
        "(letters, optional (\",\", before letter, letters)), repeated, separated by \",\"",
        // Under a bound.
        "exactly 2 of (\"a\", optional \",a\"), separated by \",\"",
        // What `text up to` passes over holds the separator.
        "(\"<\", text up to and including \">\"), repeated, separated by \",\"",
        // Inside an item of an outer list.
        "(letters, \":\", (letters, repeated, separated by \",\")), repeated, separated by \",\"",
    ] {
        split_refusal(body);
    }
}

/// Every budget too small for the whole compilation refuses it, and the
/// largest of them are refused by this check, not only by the VM's.
#[test]
fn a_split_check_that_runs_out_of_budget_is_an_error() {
    let source =
        "pattern p:\n    whole text\n    (\"k\", before \",\"), repeated, separated by \",\"\n";
    let mut options = Options::default();
    let mut unfinished = 0;
    for steps in 1..100_000 {
        options.vm.max_ambiguity_check_steps = steps;
        match compile(source, None, &Parameters::new(), &options) {
            Ok(_) => break,
            Err(found) => {
                assert_eq!(found.codes(), [Code::AmbiguityCheckLimit], "{steps}");
                unfinished += usize::from(found.0[0].message.contains("separated list"));
            }
        }
    }
    assert!(unfinished > 0 && options.vm.max_ambiguity_check_steps < 99_999);
}

/// SAFEX20 §7.2: the harmless-split check runs past a look-around.
#[test]
fn a_look_around_no_longer_stops_the_warning_check() {
    for (body, expected) in [
        (
            "(digits, before \";\"), repeated, separated by \";\"",
            &[][..],
        ),
        ("at least 1 of (letters as a whole word, \";\")", &[][..]),
        (
            "at least 1 of (at least 1 of (digit), not before letter)",
            &[Code::AmbiguousRepetitionW][..],
        ),
    ] {
        let p = built(body).unwrap_or_else(|e| panic!("{body}: {e}"));
        let codes: Vec<Code> = p.warnings.iter().map(|d| d.code).collect();
        assert_eq!(codes, expected, "{body}");
    }
}

/// Is `body` refused by the list check, with these many items each way?
fn hand_refused(body: &str) {
    let (_, one, two) = split_refusal(body);
    assert!(!one.is_empty() && !two.is_empty(), "{body}");
}

const DAY: &str = "(exactly 4 of digit, \"-\", exactly 2 of digit)";
const QUERY: &str = "(\"http://\", letters, optional (\"?\", at least 1 of (letter or \",\")))";
const QUOTED: &str = "(\"\\\"\", any number of (any character except \"\\\"\"), \"\\\"\")";

/// A quoted value that holds no comma, so no cut at a comma reaches into it.
const PLAIN: &str =
    "(\"\\\"\", any number of (any character except \"\\\"\" except \",\"), \"\\\"\")";

/// `X, any number of (S, X)` is the same list as `X, repeated, separated by
/// S`, and lowers to the same IR. Writing it out must not turn the check off
/// (CWE-436, CWE-20).
#[test]
fn a_list_written_out_by_hand_is_judged() {
    // The third: a quoted value that may hold the separator.
    let value = "(letters, \"=\", either letters or (\"\\\"\", \
         any number of (any character except \"\\\"\"), \"\\\"\"))";
    for (item, separator) in [
        (DAY, "\"-\""),
        (QUERY, "\",\""),
        (QUOTED, "\",\""),
        (value, "\", \""),
    ] {
        hand_refused(&format!("{item}, any number of ({separator}, {item})"));
    }
}

/// A quoted item that cannot hold the separator splits one way, written
/// either way.
#[test]
fn a_safe_list_written_out_by_hand_compiles() {
    for body in [
        format!("{PLAIN}, any number of (\",\", {PLAIN})"),
        format!("{PLAIN}, any number of (\",\", {PLAIN}), \",\""),
        "digits, any number of (\",\", digits)".to_owned(),
        "any number of (letters, \",\"), letters".to_owned(),
        "optional (letters, any number of (\", \", letters))".to_owned(),
        "\"a=\", digits, any number of (\"&a=\", digits)".to_owned(),
        "\"<\", any number of (letters, \"/\"), \">\"".to_owned(),
        "digits, \"-\", digits, any number of (\",\", digits, \"-\", digits)".to_owned(),
        "letter, any number of (letter or digit)".to_owned(),
        // A repetition in steps, not a list: one digit or three.
        "digit, optional (digit, digit)".to_owned(),
        "\"-\", any number of (\"-\", \"-\")".to_owned(),
    ] {
        match built(&body) {
            Ok(p) => assert!(p.warnings.is_empty(), "{body}: {:?}", p.warnings),
            Err(e) => panic!("{body}: {e}"),
        }
    }
}

#[test]
fn every_way_of_writing_the_list_out_is_judged() {
    let d = DAY;
    for body in [
        // The mirrored form.
        format!("any number of ({d}, \"-\"), {d}"),
        format!("\"-\", any number of ({d}, \"-\"), {d}"),
        // Wrapped in `optional`, whole or in part.
        format!("optional ({d}, any number of (\"-\", {d}))"),
        format!("{d}, optional (any number of (\"-\", {d}))"),
        format!("{d}, optional (\"-\", {d}, any number of (\"-\", {d}))"),
        format!("{d}, optional (\"-\", {d}, optional (\"-\", {d}))"),
        // Bounded, and with copies written out before or after.
        format!("{d}, at most 3 of (\"-\", {d})"),
        format!("{d}, \"-\", {d}, optional (\"-\", {d})"),
        format!("{d}, optional (\"-\", {d}), optional (\"-\", {d})"),
        format!("{d}, any number of (\"-\", {d}), \"-\", {d}"),
        // Groups, captures and literals cut differently.
        "(capture y: exactly 4 of digit), \"-\", exactly 2 of digit, \
         any number of (\"-\", (exactly 4 of digit, \"-\"), exactly 2 of digit)"
            .to_owned(),
        "\"ab\", any number of (\"b\", \"ab\")".to_owned(),
        // A declared list, then more of it.
        format!("({d}, repeated, separated by \"-\"), any number of (\"-\", {d})"),
    ] {
        hand_refused(&body);
    }
}

/// The same item through a snippet on one side and written out on the other.
#[test]
fn a_hand_written_list_is_seen_through_snippets() {
    let source = format!(
        "snippet day:\n    exactly 4 of digit, \"-\", exactly 2 of digit\n\n\
         pattern p:\n    whole text\n    day, any number of (\"-\", {DAY})\n"
    );
    let refused = compile(&source, None, &Parameters::new(), &Options::default())
        .expect_err("split two ways");
    assert_eq!(refused.codes(), [Code::AmbiguousSeparator]);
}

/// Every list of a pattern is judged, not only the first.
#[test]
fn a_second_list_after_a_safe_one_is_judged() {
    split_refusal(
        "(letters, repeated, separated by \",\"), \";\", \
         ((letters, optional \"-\"), repeated, separated by \"-\")",
    );
}

/// `each line` takes CR and LF out of the alphabet, and nothing else.
#[test]
fn a_list_on_each_line_is_judged_with_every_other_character() {
    let source = "pattern p:\n    each line\n    \
        (at least 1 of \"7\", optional \" 7\"), repeated, separated by \" \"\n";
    let refused =
        compile(source, None, &Parameters::new(), &Options::default()).expect_err("split two ways");
    assert_eq!(refused.codes(), [Code::AmbiguousSeparator]);
}

/// A position test does not hold in every round, so a split found in one
/// round alone is one that **may** be there.
#[test]
fn a_split_past_a_position_test_is_one_that_may_be_there() {
    for body in [
        "\"x\", any number of (optional (start of text, \"q\"), optional \"q\", \";\")",
        "\"x\", any number of (optional (start of line, \"q\"), optional \"q\", \";\")",
    ] {
        let p = built(body).unwrap_or_else(|e| panic!("{body}: {e}"));
        assert_eq!(p.warnings.len(), 1, "{body}: {:?}", p.warnings);
        let message = &p.warnings[0].message;
        assert!(message.contains("may be split"), "{body}: {message}");
    }
}

/// A witness that needs characters around the list shows them.
#[test]
fn a_witness_that_needs_surrounding_text_shows_it() {
    let Err(Diagnostics(found)) = built("\"a\", repeated, separated by (\"a\", before \",,,\")")
    else {
        panic!("accepted");
    };
    let help = found[0].help.clone().expect("a witness");
    assert!(help.contains("\",,,\" after it"), "{help}");
}

/// A character that reads plainly is preferred to a line break.
#[test]
fn a_witness_does_not_use_a_line_break_it_does_not_need() {
    let (text, _, _) =
        split_refusal("(exactly 2 of (any character except \";\")), repeated, separated by \",\"");
    assert!(!text.contains("\\u{d}") && !text.contains("\\n"), "{text}");
}

/// Two items of this list cannot be mistaken; three can, because `,a,` then
/// reaches into the middle one. The copy written beside it makes the third.
#[test]
fn a_copy_beside_a_declared_list_is_counted_with_it() {
    let pair = "(between 1 and 2 of \"a\", separated by (either \",\" or \",a,\"))";
    let round = "(either \",\" or \",a,\")";
    assert!(built(pair).is_ok(), "{:?}", built(pair));
    split_refusal(&format!("{pair}, optional ({round}, \"a\")"));
    split_refusal(&format!("optional (\"a\", {round}), {pair}"));
}
