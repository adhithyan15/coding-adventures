//! Every node tag and prop name resolves against a closed roster, and a bare
//! value resolves only to its declared spelling (UI29 §2.5 and §3.4, #23294).

use moslayout_compiler::{
    compile, compile_with_components, CompileError, EnclosingPackage, ErrorKind,
};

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
    for (body, right) in [
        ("For ( eahc : slot: title , as : t ) { Text }", "each"),
        ("If ( whne : slot: title ) { Text }", "when"),
    ] {
        let errors = check(body).expect_err(body);
        let hint = format!("did you mean `{right}`?");
        assert!(
            errors.iter().any(|e| e.message.contains(&hint)),
            "{errors:?}"
        );
    }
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
        "Box [ cell ] ( width : 2 , min-height : 3 , background : title , \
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
    let package = EnclosingPackage {
        name: "mosaic-pkg-lib",
        exports: &siblings,
    };
    compile_with_components(source, None, Some(&package)).expect("sibling");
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

// ---------------------------------------------------------------------------
// Security review follow-ups (#23294)
// ---------------------------------------------------------------------------

/// M1: 200 emits of 200 parameters, one node that names them all, and 20,000
/// unknown props. Looking each prop up in every parameter of every emit is
/// 8 × 10^8 comparisons; the bound is far above what two set lookups a prop
/// cost and far below that.
#[test]
fn many_emits_times_many_parameters_times_many_props_stays_cheap() {
    let mil: String = (0..200)
        .map(|e| {
            let params: Vec<String> = (0..100).map(|k| format!("p{k} : number")).collect();
            format!("emit on{e} ( {} ) ; ", params.join(", "))
        })
        .collect();
    let descriptor = mosmodel_compiler::compile(&format!("component Card {{ {mil} }}"))
        .expect("interface")
        .descriptor_json;
    let mut props: Vec<String> = (0..200)
        .map(|e| format!("onClick : emit : on{e}"))
        .collect();
    props.extend(std::iter::repeat_n("q : 1".to_string(), 20_000));
    let source = format!("layout Card {{ Box ( {} ) }}", props.join(", "));
    let ast = moslayout_compiler::parse_layout(&source).expect("parses");
    let def = moslayout_compiler::analyze(&ast).expect("analyzes");

    let start = std::time::Instant::now();
    let errors = moslayout_compiler::validate(&def, Some(&descriptor)).expect_err("q");
    let took = start.elapsed();
    println!("validate took {took:?}");
    assert!(took.as_secs() < 3, "validate took {took:?}");
    assert_eq!(errors.len(), 101);
}

/// M3: the other frameworks' spellings are refused with what to write.
#[test]
fn slot_and_src_shorthands_are_refused_with_the_prop_to_write() {
    for (body, write) in [
        ("Text ( slot : title )", "content"),
        ("Image ( slot : title )", "source"),
        ("Image ( src : title )", "source"),
    ] {
        let message = refused(body, ErrorKind::UnknownProp);
        assert!(
            message.ends_with(&format!("; write `{write}:`")),
            "{message}"
        );
    }
}

/// M2, the half the layout can check: a state needs a part to be styled on.
#[test]
fn a_state_predicate_needs_a_part_name() {
    let message = refused(
        "Box ( state-when-selected : slot: title )",
        ErrorKind::InvalidPrimitiveUsage,
    );
    assert!(message.contains("needs a part name"), "{message}");
    check("Box [ cell ] ( state-when-selected : slot: title )").expect("named");
}

/// L1 and L2: a payload prop is a value named after a parameter of the emit
/// in `onClick` / `onTap`, with or without an interface.
#[test]
fn an_emit_under_an_unknown_name_is_never_a_payload_prop() {
    for body in [
        "Box ( contnet : emit: onPick )",
        "Box ( onClick : emit: onPick , contnet : emit: onPick )",
        "Box ( onClick : emit: onPick , row : emit: onPick )",
    ] {
        refused(body, ErrorKind::UnknownProp);
        let source = format!("layout Card {{ Column {{ {body} }} }}");
        assert!(compile(&source, None).is_err(), "{body}");
    }
    // Only `onClick` / `onTap` carry a payload.
    refused(
        "Box ( onFocus : emit: onPick , row : 1 )",
        ErrorKind::UnknownProp,
    );
    check("Box ( onTap : emit: onPick , row : 1 )").expect("a parameter");
    // Without an interface the parameters of a clicked emit are unknown, and
    // a node with no emit still takes only its own props.
    compile(
        "layout C { Column { Box ( onClick : emit: a , row : 1 ) } }",
        None,
    )
    .expect("unknown");
    assert!(compile("layout C { Column { Box ( row : 1 ) } }", None).is_err());
}

/// L-a: a bare tag that is both a kernel name and an export of the layout's
/// package is refused, naming both readings.
#[test]
fn a_tag_that_is_both_a_primitive_and_a_sibling_is_ambiguous() {
    let exports = ["Input".to_string(), "Column".to_string()].into();
    let package = EnclosingPackage {
        name: "mosaic-pkg-grid",
        exports: &exports,
    };
    let source = "layout C { Box { Column } }";
    let errors = compile_with_components(source, None, Some(&package)).expect_err("ambiguous");
    assert_eq!(
        errors[0].message,
        "`C` layout: `Column` at Box > Column#1 is both a kernel primitive and this \
         package's component; write `pkg::mosaic-pkg-grid::Column` for the component"
    );
    // The qualified spelling is the component; a component's own name is the
    // primitive, since it cannot mount itself.
    for source in [
        "layout C { Box { pkg::mosaic-pkg-grid::Column } }",
        "layout Column { Column { Box } }",
    ] {
        compile_with_components(source, None, Some(&package)).expect(source);
    }
    // With no enclosing package there is one reading.
    compile(source, None).expect("kernel Column");
}

/// L4: every kind of report is cut to size and counted under the cap.
#[test]
fn unknown_references_and_control_flow_props_are_bounded_too() {
    let long = "x".repeat(10_000);
    let many = |prop: &str| vec![prop; 500].join(", ");
    for body in [
        format!("Text ( content : slot: {long} )"),
        format!("Box ( onClick : emit: {long} )"),
        format!("If ( when : slot: title , {long} : 1 ) {{ Text }}"),
        format!("Box ( {} )", many("content : slot: nope")),
        format!("Box ( {} )", many("onClick : emit: nope")),
        format!("If ( when : slot: title , {} ) {{ Text }}", many("zz : 1")),
    ] {
        let errors = check(&body).expect_err("refused");
        let size: usize = errors.iter().map(|e| e.message.len()).sum();
        assert!(
            errors.len() <= 104 && size < 40_000,
            "{} {size}",
            errors.len()
        );
    }
}

/// L5: the summary of what the cap cut carries the kind that was cut.
#[test]
fn the_cap_summary_has_the_kind_that_was_cut() {
    for (prop, kind) in [
        ("content : slot: nope", ErrorKind::UnknownSlot),
        ("onClick : emit: nope", ErrorKind::UnknownEmit),
        ("zz : 1", ErrorKind::UnknownProp),
    ] {
        let body = format!("Text ( {} )", vec![prop; 150].join(", "));
        let errors = check(&body).expect_err("refused");
        let summary = errors
            .iter()
            .find(|e| e.message.contains("omitted") && e.kind == kind);
        assert!(summary.is_some(), "{prop}: {:?}", errors.last());
    }
}
