//! Whatever name the layout compiler accepts in an expression, the React
//! output declares (#23011).
//!
//! An emitter declares a slot or a `For` binding in its camelCase form and
//! copies expression text as written. So the compiler's idea of "bound" is
//! only right if every identifier it lets through is one the emitted code
//! declares. This test compiles each spelling of each name and, where the
//! compiler accepts it, reads the TSX: no identifier in the expression may be
//! free. `( selected-index )` would read `selected` and `index`, which
//! nothing declares.

use std::collections::BTreeSet;

use mosaic_package_artifact_builder::compose_component_with_model;

const MIL: &str = r#"component Fx {
  slot options : list<text> ;
  slot selected-index : number ;
  slot Label : text ;
}"#;

/// The TSX of a layout whose loop binds `note-type` and `I` around one
/// `Text` showing `( expr )`, or `None` if it does not compile.
fn react(expr: &str) -> Option<String> {
    let layout = format!(
        "layout Fx {{ Column [ root ] {{ \
         For ( each: slot: options , as: note-type , index: I ) {{ \
         Text ( content: ( {expr} ) ) }} }} }}"
    );
    let model = mosmodel_compiler::compile(MIL).expect("fixture interface");
    let composed =
        compose_component_with_model("Fx", model, &layout, "style Fx { }", &[], None).ok()?;
    let emitted = mosaic_emit_react::pipeline::from_pipeline(
        &composed.model.component,
        &composed.layout.def,
        &composed.style,
    )
    .expect("an accepted layout emits");
    Some(emitted.output)
}

/// The JavaScript identifiers of `code`, string literals left out. A `-` is
/// not part of one.
fn identifiers(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in code.chars().chain([' ']) {
        if quoted {
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
        } else if c.is_ascii_alphanumeric() || c == '_' || c == '$' {
            word.push(c);
        } else {
            quoted = c == '"';
            if word.starts_with(|c: char| !c.is_ascii_digit()) {
                out.push(word.clone());
            }
            word.clear();
        }
    }
    out
}

/// What the component declares: its destructured props and the parameters of
/// each `.map` callback.
fn declared(tsx: &str) -> BTreeSet<String> {
    let props = tsx
        .split_once("export function Fx({")
        .and_then(|(_, rest)| rest.split_once("}: FxProps"))
        .expect("destructured props")
        .0;
    let mut out: BTreeSet<String> = identifiers(props).into_iter().collect();
    for callback in tsx.split(".map((").skip(1) {
        let params = callback.split_once(") =>").expect("callback").0;
        out.extend(identifiers(params));
    }
    out
}

#[test]
fn an_accepted_expression_reads_no_free_identifier() {
    let names = [
        "options",
        "selected-index",
        "selectedIndex",
        "selected-Index",
        "SelectedIndex",
        "Label",
        "label",
        "note-type",
        "noteType",
        "NoteType",
        "I",
        "i",
    ];
    let mut accepted = BTreeSet::new();
    for name in names {
        for expr in [
            name.to_string(),
            format!("{name} == 1"),
            format!("options[{name}]"),
            format!("!({name} && true)"),
        ] {
            let Some(tsx) = react(&expr) else { continue };
            let bound = declared(&tsx);
            let body = tsx.split_once("return (").expect("body").1;
            let shown = body
                .split_once("<span>{")
                .and_then(|(_, rest)| rest.split_once("}</span>"))
                .expect("the expression")
                .0;
            for word in identifiers(shown) {
                assert!(
                    word == "true" || bound.contains(&word),
                    "`( {expr} )` compiled, but `{word}` is free in {shown}"
                );
            }
            accepted.insert(name);
        }
    }
    // The walk is not vacuous, and only bound spellings got through.
    assert_eq!(
        accepted,
        BTreeSet::from(["i", "label", "noteType", "options", "selectedIndex"])
    );
}
