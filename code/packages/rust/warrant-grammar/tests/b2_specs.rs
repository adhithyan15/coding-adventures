//! D005b2 source-level fixture admission, independent of generated observer code.

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::{parse_evidence_bindings, StateRole};
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::state_roles::{
    derive_checked_state_roles, CheckedStateRolePlan, EvidenceSourceContext, InitArgumentIdentity,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

#[path = "support/b2_runner.rs"]
#[allow(dead_code)]
mod runner;

fn derive_plan(name: &str, spec: &str, bindings: &str) -> Result<CheckedStateRolePlan, String> {
    let source = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let document = parse_document(&layout, &source, ParserLimits::default())
        .unwrap_or_else(|error| panic!("{name}: parse: {error:?}"));
    let checked =
        check_warrant(&document).unwrap_or_else(|error| panic!("{name}: type-check: {error:?}"));
    let parsed_bindings = parse_evidence_bindings(bindings)
        .unwrap_or_else(|error| panic!("{name}: bindings: {error:?}"));
    derive_checked_state_roles(
        &document,
        &checked,
        &parsed_bindings,
        EvidenceSourceContext {
            warrant: &source,
            bindings: bindings.as_bytes(),
        },
        &sha256_hex(spec.as_bytes()),
    )
    .map_err(|error| format!("{error:?}"))
}

fn parse_and_check(name: &str, spec: &str, bindings: &str) {
    let plan = derive_plan(name, spec, bindings)
        .unwrap_or_else(|error| panic!("{name}: role plan: {error}"));
    assert_eq!(plan.spec_sha256, sha256_hex(spec.as_bytes()));
    assert_eq!(plan.bindings_sha256, sha256_hex(bindings.as_bytes()));
    assert_eq!(plan.roles.len(), 2);
    assert_eq!(plan.roles[0].op, "start");
    assert_eq!(plan.roles[0].role, StateRole::Init);
    assert_eq!(plan.roles[0].state_type, "State");
    assert_eq!(
        plan.roles[0]
            .init_example
            .as_ref()
            .map(|example| example.name.as_str()),
        Some("start_honest")
    );
    assert_eq!(plan.roles[1].op, "advance");
    assert_eq!(plan.roles[1].role, StateRole::Step);
    assert_eq!(plan.roles[1].state_type, "State");
    assert_eq!(
        plan.roles[1].closure.as_ref().map(|row| row.row),
        Some(if name == "positive" { 3 } else { 2 })
    );
}

#[test]
fn initializer_selector_identity_is_source_derived_and_absence_is_distinct() {
    let spec = include_str!("fixtures/b2_roles.warrant");
    for (name, binding, selected) in [
        (
            "pass",
            include_str!("fixtures/b2_roles.bindings"),
            Some("start_honest"),
        ),
        (
            "actual-failure",
            include_str!("fixtures/b2_init_fail.bindings"),
            Some("start_actual_failure"),
        ),
        (
            "false-admission",
            include_str!("fixtures/b2_init_false.bindings"),
            Some("start_false_admission"),
        ),
        (
            "absent-selector",
            include_str!("fixtures/b2_init_absent.bindings"),
            None,
        ),
    ] {
        let plan = derive_plan(name, spec, binding)
            .unwrap_or_else(|error| panic!("{name}: role plan: {error}"));
        let init = plan.roles.first().expect("initializer role");
        assert_eq!(
            init.init_example
                .as_ref()
                .map(|example| example.name.as_str()),
            selected,
            "{name} selector identity"
        );
        if let Some(selected) = selected {
            assert!(
                matches!(
                    &init.init_example.as_ref().unwrap().argument,
                    InitArgumentIdentity::Ground { config_type, .. } if config_type == "U8"
                ),
                "{name} config type for {selected}"
            );
        }
    }

    let malformed = derive_plan(
        "malformed-selector",
        spec,
        include_str!("fixtures/b2_init_malformed.bindings"),
    )
    .expect_err("a missing selected example is not a valid initializer witness");
    assert!(malformed.contains("missing_initializer_example"));
}

#[test]
fn b2_only_documents_isolate_initializer_and_postcondition_gates() {
    let init_spec = include_str!("fixtures/b2_init_only.warrant");
    assert!(!init_spec.contains("ensures"));
    assert!(!init_spec.contains("bound"));
    let init = derive_plan(
        "init-only",
        init_spec,
        include_str!("fixtures/b2_init_only.bindings"),
    )
    .unwrap_or_else(|error| panic!("init-only role plan: {error}"));
    assert_eq!(init.roles.len(), 1);
    assert_eq!(init.roles[0].op, "start");
    assert_eq!(init.roles[0].role, StateRole::Init);
    assert_eq!(init.roles[0].closure, None);
    assert_eq!(
        init.roles[0]
            .init_example
            .as_ref()
            .map(|example| example.name.as_str()),
        Some("start_honest")
    );

    let post_spec = include_str!("fixtures/b2_post_only.warrant");
    assert!(post_spec.contains("ensures advance:"));
    assert!(post_spec.contains("ensures marker:"));
    assert!(!post_spec.contains("  bound "));
    let post = derive_plan(
        "post-only",
        post_spec,
        include_str!("fixtures/b2_post_only.bindings"),
    )
    .unwrap_or_else(|error| panic!("post-only role plan: {error}"));
    assert_eq!(post.roles.len(), 2);
    assert_eq!(post.roles[0].op, "start");
    assert_eq!(post.roles[1].op, "advance");
    assert_eq!(post.roles[1].closure.as_ref().map(|row| row.row), Some(2));
    assert!(!post.roles.iter().any(|role| role.op == "marker"));
}

#[test]
fn b2_role_and_positive_bundle_specs_are_admitted() {
    for (name, spec, bindings) in [
        (
            "roles",
            include_str!("fixtures/b2_roles.warrant"),
            include_str!("fixtures/b2_roles.bindings"),
        ),
        (
            "positive",
            include_str!("fixtures/b2_positive.warrant"),
            include_str!("fixtures/b2_positive.bindings"),
        ),
    ] {
        parse_and_check(name, spec, bindings);
    }
}
