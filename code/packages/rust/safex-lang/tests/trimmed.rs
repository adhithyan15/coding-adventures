//! `capture NAME: X, trimmed` (SAFEX20 §4.8), from source to a result.

use safex_lang::{compile, explain, lower_ir, Modules, Options, Parameters};
use safex_vm::ir::ValueModifier;
use safex_vm::NodeKind;

fn compiled(source: &str) -> safex_lang::CompiledPattern {
    compile(source, None, &Parameters::new(), &Options::default())
        .unwrap_or_else(|e| panic!("{}", e.render(source)))
}

/// The one error `source` is refused with: its code and the bytes it names.
fn refused(source: &str) -> (&'static str, &str) {
    let e = compile(source, None, &Parameters::new(), &Options::default())
        .expect_err("the pattern must be refused");
    assert_eq!(e.0.len(), 1, "{}", e.render(source));
    let d = &e.0[0];
    (d.code.as_str(), &source[d.span.start..d.span.end])
}

/// SAFEX20 §5 as written.
const AS_SPECIFIED: &str = "pattern magic_comment:
    each line
    \"#\", optional spaces, \"@\"
    capture name: at least 1 of ascii letter or digit or \"_\"
    either:
        end of line
    or:
        spaces
        capture value: rest of line, trimmed
";

/// §5 with the value required to start at a character that is not a space,
/// which is what the raw comparison can accept.
///
/// The exclusion is `" "` and not `whitespace`: `spaces` before the value takes
/// U+0020 only, so excluding a tab as well would leave it to nobody and the
/// whole line would silently fail to match.
const MAGIC: &str = "pattern magic_comment:
    each line
    \"#\", optional spaces, \"@\"
    capture name: at least 1 of ascii letter or digit or \"_\"
    either:
        end of line
    or:
        spaces
        optional capture value: (any character except a line break except \" \", rest of line), trimmed
";

#[test]
fn the_magic_comment_of_section_5_compiles_and_runs() {
    let p = compiled(MAGIC);
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    let values = |text: &str| {
        let found = p.find(text).unwrap()?;
        Some(
            found
                .captures
                .iter()
                .map(|c| c.clone().map(|r| text[r].to_owned()))
                .collect::<Vec<_>>(),
        )
    };
    let some = |name: &str, value: Option<&str>| {
        Some(vec![Some(name.to_owned()), value.map(str::to_owned)])
    };
    assert_eq!(values("#@ab"), some("ab", None));
    assert_eq!(
        values("x\n# @ab   one two \t\ny"),
        some("ab", Some("one two"))
    );
    assert_eq!(values("#@ab   "), some("ab", None));
    assert_eq!(values("#@a x\u{a0}"), some("a", Some("x\u{a0}")));
    assert_eq!(values("#@a-x"), None);
    // A tab or another whitespace character after the spaces is part of the
    // raw value, and is trimmed off it.
    assert_eq!(values("#@a \tfoo"), some("a", Some("foo")));
    assert_eq!(values("#@a \u{b}y"), some("a", Some("y")));
    // Absent and empty differ. Spaces alone leave nothing for the capture, so
    // it is absent; a tab is captured and trimmed to the empty text.
    assert_eq!(values("#@a   "), some("a", None));
    assert_eq!(values("#@a \t"), some("a", Some("")));
}

/// The example as SAFEX20 §5 writes it needs a check that compares trimmed
/// values. Until then the spaces before the value are reported.
#[test]
fn the_specified_form_is_still_refused_as_ambiguous() {
    let e = compile(AS_SPECIFIED, None, &Parameters::new(), &Options::default())
        .expect_err("over-refused");
    assert_eq!(e.codes(), [safex_lang::Code::AmbiguousSteps], "{e}");
}

#[test]
fn every_operation_reads_the_trimmed_value() {
    let p = compiled(
        "pattern p:\n    anywhere in the text\n    \"<\"\n    \
         capture v: text up to \">\", trimmed\n    \">\"\n",
    );
    let text = "< a > <b  > <   >";
    let all = p.find_all(text).unwrap();
    let values: Vec<_> = all
        .iter()
        .map(|m| &text[m.captures[0].clone().unwrap()])
        .collect();
    assert_eq!(values, ["a", "b", ""]);
    // Matching is that of the untrimmed pattern.
    assert_eq!(all[0].span, 0..5);
    assert_eq!(p.replace(text, "[{v}]").unwrap(), "[a] [b] []");
    assert_eq!(p.split(text).unwrap(), ["", " ", " ", ""]);
}

#[test]
fn it_lowers_to_the_vm_modifier() {
    let ir = lower_ir(
        "pattern p:\n    whole text\n    capture v: rest of text, trimmed\n",
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::none(),
    )
    .expect("lowers");
    assert!(ir.nodes.iter().any(|n| matches!(
        n.kind,
        NodeKind::Capture {
            modifier: ValueModifier::Trimmed,
            ..
        }
    )));
}

/// Equality compares raw text, so a trimmed capture cannot be compared.
#[test]
fn a_trimmed_capture_cannot_be_compared() {
    let source = "pattern p:\n    whole text\n    capture q: exactly 2 of digit, trimmed\n    \
                  the same text as q\n";
    assert_eq!(refused(source), ("SFX-PRIM-007", "q"));
}

#[test]
fn explain_says_the_value_is_trimmed() {
    let text = explain(MAGIC, &Parameters::new(), &Options::default()).expect("parses");
    assert!(
        text.contains("with surrounding whitespace removed"),
        "{text}"
    );
    // The one issue is the warning every captured `rest of line` carries.
    assert!(text.contains("SFX-CAP-003-W"), "{text}");
    assert!(!text.contains("error["), "{text}");
}
