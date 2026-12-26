//! Every node tag and prop name resolves against a closed roster, and a bare
//! value resolves only to its declared spelling (UI29 §2.5 and §3.4, #23294).

use moslayout_compiler::{compile, CompileError, ErrorKind};

const MIL: &str = r#"component Card {
  slot title : text ;
  slot selected-index : number ;
  emit onPick ( row : number ) ;
  emit onClick ;
}"#;

fn check(body: &str) -> Result<(), Vec<CompileError>> {
    let descriptor = mosmodel_compiler::compile(MIL)
        .expect("fixture interface")
        .descriptor_json;
    let source = format!("layout Card {{ Column [ root ] {{ {body} }} }}");
    compile(&source, Some(&descriptor)).map(drop)
}

fn refused(body: &str, kind: ErrorKind) -> String {
    let errors = check(body).expect_err(body);
    let hit = errors.iter().find(|e| e.kind == kind);
    hit.unwrap_or_else(|| panic!("{body}: {errors:?}"))
        .message
        .clone()
}

#[test]
fn a_misspelt_prop_is_refused_and_the_nearest_name_suggested() {
    let message = refused("Text ( contnet : title )", ErrorKind::UnknownProp);
    assert_eq!(
        message,
        "`Card` layout: `Text` has no prop `contnet` in `Text ( contnet: … )` at \
         Column[root] > Text#1; did you mean `content`?"
    );
}

#[test]
fn a_misspelt_control_flow_prop_suggests_too() {
    let message = refused(
        "For ( eahc : slot: title , as : t ) { Text }",
        ErrorKind::InvalidPrimitiveUsage,
    );
    assert!(message.contains("did you mean `each`?"), "{message}");
    let message = refused(
        "If ( whne : slot: title ) { Text }",
        ErrorKind::InvalidPrimitiveUsage,
    );
    assert!(message.contains("did you mean `when`?"), "{message}");
}

#[test]
fn an_unknown_tag_is_refused_and_the_nearest_one_suggested() {
    for (body, wrong, right) in [
        ("Txet ( content : title )", "Txet", "Text"),
        ("Colum [ a ] { Text }", "Colum", "Column"),
        ("HostButon ( label : title )", "HostButon", "HostButton"),
    ] {
        let message = refused(body, ErrorKind::UnknownPrimitive);
        assert!(
            message.contains(&format!("unknown node `{wrong}`"))
                && message.ends_with(&format!("did you mean `{right}`?")),
            "{message}"
        );
    }
}

#[test]
fn the_roster_applies_without_an_interface() {
    for body in ["Txet", "Text ( contnet : title )"] {
        let source = format!("layout Card {{ Column {{ {body} }} }}");
        assert!(compile(&source, None).is_err(), "{body}");
    }
}

#[test]
fn a_bare_value_is_never_case_folded() {
    for word in [
        "selected-Index",
        "SelectedIndex",
        "Selected-index",
        "Title",
        "tiTle",
    ] {
        let message = refused(
            &format!("Text ( content : {word} )"),
            ErrorKind::UnboundName,
        );
        assert!(message.contains("did you mean"), "{message}");
    }
    // The declared spelling and its camelCase form stay.
    for word in ["selected-index", "selectedIndex", "title"] {
        check(&format!("Text ( content : {word} )")).unwrap_or_else(|e| panic!("{word}: {e:?}"));
    }
}

#[test]
fn shared_style_and_state_props_are_accepted_on_visual_nodes() {
    check(
        "Box ( width : 2 , min-height : 3 , background : title , \
         state-when-selected : title , onClick : emit: onClick )",
    )
    .expect("bound style props");
    refused("Box ( stat-when-selected : title )", ErrorKind::UnknownProp);
    refused(
        "For ( each : slot: title , as : t , width : 2 ) { Text }",
        ErrorKind::InvalidPrimitiveUsage,
    );
}

/// UI37: a prop named after a parameter of an emit the node references.
#[test]
fn a_payload_prop_is_named_after_the_referenced_emit() {
    check("Box ( onClick : emit: onPick , row : 1 )").expect("payload prop");
    refused(
        "Box ( onClick : emit: onPick , rwo : 1 )",
        ErrorKind::UnknownProp,
    );
    refused(
        "Box ( onClick : emit: onClick , row : 1 )",
        ErrorKind::UnknownProp,
    );
    refused("Box ( row : 1 )", ErrorKind::UnknownProp);
    refused(
        "HostButton ( onClick : emit: onPick , row : 1 )",
        ErrorKind::UnknownProp,
    );
}

#[test]
fn a_package_call_site_is_left_to_the_resolver() {
    check("pkg::lib::Card ( anything : title )").expect("the resolver checks call sites");
}

#[test]
fn a_sibling_component_is_known_only_when_named() {
    let source = "layout Card { Column { Cell ( value : 1 ) } }";
    let siblings = std::collections::HashSet::from(["Cell".to_string()]);
    moslayout_compiler::compile_with_components(source, None, &siblings).expect("sibling");
    assert!(compile(source, None).is_err());
}

#[test]
fn reports_are_capped() {
    let errors = check(&"Txet ".repeat(150)).expect_err("unknown tags");
    assert_eq!(errors.len(), 101);
    assert!(errors[100].message.contains("50 more"), "{:?}", errors[100]);
}

// ---------------------------------------------------------------------------
// Hostile layouts: the text of a report is bounded by the compiler, not by the
// layout's author.
// ---------------------------------------------------------------------------

#[test]
fn a_very_long_tag_or_prop_name_is_not_echoed_whole() {
    let long = "x".repeat(100_000);
    for body in [format!("T{long}"), format!("Text ( {long} : title )")] {
        let errors = check(&body).expect_err("unknown name");
        let size: usize = errors.iter().map(|e| e.message.len()).sum();
        assert!(size < 2_000, "{size} bytes of report");
    }
}

#[test]
fn a_very_deep_path_is_shortened() {
    let mut body = "Txet".to_string();
    for _ in 0..40 {
        body = format!("Column {{ {body} }}");
    }
    let message = refused(&body, ErrorKind::UnknownPrimitive);
    assert!(message.contains("at … > Column#1 > "), "{message}");
    assert!(message.len() < 600, "{}", message.len());
}

/// Many emit references and many unknown props on one node: the payload names
/// are looked up, not copied once per reference.
#[test]
fn many_emit_references_and_many_parameters_stay_cheap() {
    let params: Vec<String> = (0..2_000).map(|k| format!("p{k} : number")).collect();
    let mil = format!(
        "component Card {{ emit onBig ( {} ) ; }}",
        params.join(", ")
    );
    let descriptor = mosmodel_compiler::compile(&mil)
        .expect("interface")
        .descriptor_json;
    let props = vec!["onClick : emit : onBig"; 10_000].join(", ");
    let source = format!("layout Card {{ Column {{ Box ( {props}, p1999 : 1, nope : 1 ) }} }}");
    let errors = compile(&source, Some(&descriptor)).expect_err("nope");
    assert_eq!(
        errors
            .iter()
            .filter(|e| e.kind == ErrorKind::UnknownProp)
            .count(),
        1,
        "{:?}",
        &errors[..errors.len().min(3)]
    );
}
