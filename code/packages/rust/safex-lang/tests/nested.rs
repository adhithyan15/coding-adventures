//! `nested OPEN and CLOSE, at most D deep, containing X` (SAFEX20 §4.9), from
//! source to a result.
//!
//! It is what regex recursion is used for: balanced brackets.
//!
//! ```text
//!   PCRE:   \((?:[0-9]|(?R))*\)          any depth, by backtracking
//!   SafeX:  nested "(" and ")", at most 3 deep, containing digit
//! ```
//!
//! The depth is stated, so the pattern is regular and runs without
//! backtracking. The VM runs one-character delimiters around one character
//! set; everything else is refused here, with the place it was written.

use safex_lang::{compile, explain, Code, Options, Parameters};

fn pattern(scope: &str, body: &str) -> String {
    format!(
        "pattern p:\n    {scope}\n    {}\n",
        body.replace('\n', "\n    ")
    )
}

fn whole(body: &str) -> String {
    pattern("whole text", body)
}

fn compiled(source: &str) -> safex_lang::CompiledPattern {
    compile(source, None, &Parameters::new(), &Options::default())
        .unwrap_or_else(|e| panic!("{}", e.render(source)))
}

/// The one error `source` is refused with: its code and the bytes it names.
fn refused_with<'s>(source: &'s str, options: &Options) -> (&'static str, &'s str) {
    let e = compile(source, None, &Parameters::new(), options)
        .expect_err("the pattern must be refused");
    assert_eq!(e.0.len(), 1, "{}", e.render(source));
    let d = &e.0[0];
    (d.code.as_str(), &source[d.span.start..d.span.end])
}

fn refused(source: &str) -> (&'static str, &str) {
    refused_with(source, &Options::default())
}

const PARENS: &str = "nested \"(\" and \")\", at most 3 deep, containing digit";

// ---- what it matches -------------------------------------------------------

#[test]
fn it_balances_to_the_depth_and_no_further() {
    let p = compiled(&whole(PARENS));
    for (text, yes) in [
        ("()", true),
        ("(1(2)3()4)", true),
        ("(((1)))", true),
        ("((((1))))", false),
        ("((1)", false),
        ("(1))", false),
        ("(a)", false),
        ("", false),
    ] {
        assert_eq!(p.is_match(text), Ok(yes), "{text}");
    }
}

/// A balanced group can be searched for, replaced and split on.
#[test]
fn groups_are_found_replaced_and_split_on() {
    let source = pattern(
        "anywhere in the text",
        "capture name: at least 1 of ascii letter\n\
         capture args: nested \"(\" and \")\", at most 4 deep, containing \
         any character except a line break",
    );
    let p = compiled(&source);
    let text = "a = f(g(x), y) + h();";
    let found = p.find_all(text).expect("find all");
    let spans: Vec<_> = found.iter().map(|m| &text[m.span.clone()]).collect();
    assert_eq!(spans, ["f(g(x), y)", "h()"]);
    assert_eq!(p.replace(text, "{name}").expect("replace"), "a = f + h;");
}

#[test]
fn what_may_be_inside() {
    for (content, inside, outside) in [
        ("digit", "12", "a"),
        ("digits", "12", "a"),
        ("(digit)", "7", "a"),
        ("\"x\"", "xx", "y"),
        ("letter or digit or \",\"", "a,1", " "),
        ("any character except a line break", "a b", "\n"),
        ("one of \"a\", \"b\"", "ab", "c"),
        ("\"k\" ignoring case", "kK", "x"),
    ] {
        let p = compiled(&whole(&format!(
            "nested \"[\" and \"]\", at most 2 deep, containing {content}"
        )));
        assert_eq!(
            p.is_match(&format!("[{inside}[{inside}]]")),
            Ok(true),
            "{content}"
        );
        assert_eq!(p.is_match("[]"), Ok(true), "{content}");
        assert_eq!(p.is_match(&format!("[{outside}]")), Ok(false), "{content}");
    }
}

/// The content names the delimiters and they are still delimiters, or the
/// depth would bound nothing.
#[test]
fn a_delimiter_is_never_content() {
    let p = compiled(&whole(
        "nested \"(\" and \")\", at most 1 deep, containing any character",
    ));
    assert_eq!(p.is_match("(a)"), Ok(true));
    assert_eq!(p.is_match("(())"), Ok(false));
}

#[test]
fn it_sits_among_other_steps() {
    let p = compiled(&whole(&format!(
        "optional {PARENS}\n\";\"\ncapture tail: {PARENS}"
    )));
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    assert_eq!(p.is_match(";()"), Ok(true));
    assert_eq!(p.is_match("((1));(2)"), Ok(true));
    assert_eq!(p.is_match("(;()"), Ok(false));
}

// ---- the restrictions, each with its code and place ------------------------

#[test]
fn delimiters_longer_than_one_character_are_not_run() {
    for delimiters in ["\"/*\" and \"*/\"", "\"(\" and \"))\""] {
        let nested = format!("nested {delimiters}, at most 2 deep, containing digit");
        let source = whole(&nested);
        assert_eq!(refused(&source), ("SFX-NYI-001", nested.as_str()));
    }
    let e = compile(
        &whole("nested \"/*\" and \"*/\", at most 2 deep, containing digit"),
        None,
        &Parameters::new(),
        &Options::default(),
    )
    .expect_err("refused");
    assert!(
        e.0[0]
            .message
            .contains("one character or one character set"),
        "{e}"
    );
}

#[test]
fn general_content_is_not_run() {
    for content in [
        "\"ab\"",
        "any number of digit",
        "(digit, letter)",
        "nested \"[\" and \"]\", at most 1 deep, containing digit",
        "rest of line",
    ] {
        let source = whole(&format!(
            "nested \"(\" and \")\", at most 2 deep, containing {content}"
        ));
        let (code, at) = refused(&source);
        assert_eq!(code, "SFX-NYI-001", "{content}");
        // The bytes named are the content that cannot be run.
        assert_eq!(at, content, "{content}");
    }
}

#[test]
fn equal_delimiters_are_refused() {
    let nested = "nested \"|\" and \"|\", at most 2 deep, containing digit";
    assert_eq!(refused(&whole(nested)), ("SFX-PRIM-004", nested));
}

#[test]
fn the_depth_has_a_floor_and_a_limit() {
    let at =
        |depth: &str| format!("nested \"(\" and \")\", at most {depth} deep, containing digit");
    let zero = at("0");
    assert_eq!(refused(&whole(&zero)), ("SFX-BOUND-001", zero.as_str()));
    assert!(compile(
        &whole(&at("64")),
        None,
        &Parameters::new(),
        &Options::default()
    )
    .is_ok());
    let over = at("65");
    assert_eq!(refused(&whole(&over)), ("SFX-LIM-003", over.as_str()));
    let mut options = Options::default();
    options.vm.max_nesting_depth_match = 2;
    let three = at("3");
    assert_eq!(
        refused_with(&whole(&three), &options),
        ("SFX-LIM-003", three.as_str())
    );
}

#[test]
fn it_cannot_sit_inside_a_look_around() {
    let source = whole(&format!("\"a\"\nbefore {PARENS}\n\"(\""));
    assert_eq!(refused(&source).0, "SFX-IR-003");
}

#[test]
fn a_group_has_no_length_bound_to_compare() {
    let source = whole(&format!("capture q: {PARENS}\n\"=\"\nthe same text as q"));
    assert_eq!(refused(&source), ("SFX-PRIM-005", "q"));
}

/// Two neighbouring steps that can both take the group are still caught.
#[test]
fn the_ambiguity_check_reads_it() {
    let source = whole(&format!(
        "optional capture a1: {PARENS}\noptional capture b1: {PARENS}"
    ));
    let e = compile(&source, None, &Parameters::new(), &Options::default()).expect_err("two ways");
    assert_eq!(e.codes(), [Code::AmbiguousSteps], "{e}");
}

#[test]
fn a_list_of_groups_is_not_judged_and_so_refused() {
    let source = whole(&format!("({PARENS}), repeated, separated by \",\""));
    let e = compile(&source, None, &Parameters::new(), &Options::default()).expect_err("refused");
    assert_eq!(e.codes(), [Code::AmbiguityCheckLimit], "{e}");
    assert!(e.0[0].message.contains("`nested`"), "{e}");
}

// ---- explain ---------------------------------------------------------------

#[test]
fn explain_names_the_bound_and_the_cost() {
    let text = explain(&whole(PARENS), &Parameters::new(), &Options::default()).expect("parses");
    assert!(text.contains("nested at most 3 deep"), "{text}");
    assert!(text.contains("cost: linear"), "{text}");
    assert!(text.contains("issues: none found"), "{text}");

    let text = explain(
        &whole("nested \"/*\" and \"*/\", at most 2 deep, containing digit"),
        &Parameters::new(),
        &Options::default(),
    )
    .expect("parses");
    assert!(text.contains("SFX-NYI-001"), "{text}");
}
