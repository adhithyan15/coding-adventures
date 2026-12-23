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
