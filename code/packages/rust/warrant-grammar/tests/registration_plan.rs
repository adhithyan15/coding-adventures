//! D171a checks the complete static registration roster independently of TFV
//! payload loading. Table identities are derived from the checked Warrant AST.

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::{parse_evidence_bindings, EvidenceBindingFile};
use coding_adventures_warrant_grammar::checker::{check_warrant, CheckedWarrantModule};
use coding_adventures_warrant_grammar::evidence::state_roles::{
    derive_checked_state_roles, EvidenceSourceContext,
};
use coding_adventures_warrant_grammar::evidence::{
    plan_evidence_registrations, EvidenceOptions, EvidenceRegistrationPlan, RegistrationCredit,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits, WarrantFile};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

fn with_plan<R>(
    spec: &str,
    binding_text: &str,
    run: impl FnOnce(&WarrantFile<'_>, &EvidenceBindingFile, &EvidenceRegistrationPlan) -> R,
) -> R {
    let source = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &source, ParserLimits::default()).expect("parse");
    let checked: CheckedWarrantModule = check_warrant(&file).expect("checked Warrant");
    let bindings = parse_evidence_bindings(binding_text).expect("bindings");
    let options = EvidenceOptions {
        package_crate: bindings.manifest.package.clone(),
        spec_path: bindings.spec.clone(),
        spec_sha256: sha256_hex(spec.as_bytes()),
        seed: bindings.seed,
        property_cases: bindings.property_cases,
        fuzz_iterations: bindings.fuzz_iterations,
        negctl_fuzz_iterations: bindings.negctl_fuzz_iterations,
        exhaustive_budget: bindings.exhaustive_budget,
        arg_types: bindings.arg_types.clone(),
        hosts: bindings.hosts.clone(),
    };
    let role_plan = if bindings.state_roles.is_empty() {
        None
    } else {
        Some(
            derive_checked_state_roles(
                &file,
                &checked,
                &bindings,
                EvidenceSourceContext {
                    warrant: &source,
                    bindings: binding_text.as_bytes(),
                },
                &options.spec_sha256,
            )
            .expect("checked state roles"),
        )
    };
    let plan =
        plan_evidence_registrations(&file, &checked, &bindings, &options, role_plan.as_ref())
            .expect("registration plan");
    run(&file, &bindings, &plan)
}

fn row<'a>(
    plan: &'a EvidenceRegistrationPlan,
    id: &str,
) -> &'a coding_adventures_warrant_grammar::evidence::PlannedRegistration {
    plan.registrations
        .iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("missing registration {id}"))
}

fn names<'a>(plan: &'a EvidenceRegistrationPlan, indexes: &[u32]) -> Vec<&'a str> {
    indexes
        .iter()
        .map(|index| plan.operation_names[*index as usize].as_str())
        .collect()
}

#[test]
fn complete_call_set_is_separate_from_filtered_role_telemetry() {
    let spec = include_str!("fixtures/b2_roles.warrant");
    let binding_text = include_str!("fixtures/b2_roles.bindings");
    with_plan(spec, binding_text, |_, _, plan| {
        assert_eq!(plan.operation_names, ["start", "advance", "marker"]);

        let dead_branch = row(
            plan,
            "warrant/b2_roles/example/advance_dead_branch_with_ordinary_call",
        );
        assert_eq!(
            names(plan, &dead_branch.source_calls),
            ["advance", "marker"]
        );
        assert_eq!(names(plan, &dead_branch.telemetry_ops), ["advance"]);
        assert_eq!(dead_branch.credit, RegistrationCredit::Subject);

        let unroled = row(plan, "warrant/b2_roles/example/marker_empty_role_roster");
        assert_eq!(names(plan, &unroled.source_calls), ["marker"]);
        assert!(unroled.telemetry_ops.is_empty());

        let model_claim = row(
            plan,
            "warrant/b2_roles/exhaustive/advance_antecedent_unavailable",
        );
        assert_eq!(names(plan, &model_claim.source_calls), ["advance"]);
        assert_eq!(names(plan, &model_claim.telemetry_ops), ["advance"]);
    });
}

#[test]
fn model_lemmas_are_registered_without_subject_credit() {
    with_plan(
        include_str!("fixtures/v9_lemmas.warrant"),
        include_str!("fixtures/v9_lemmas.bindings"),
        |_, _, plan| {
            let lemma = row(plan, "warrant/v9_lemmas/lemma/closed_true");
            assert_eq!(lemma.kind, "lemma");
            assert_eq!(lemma.claim, "closed_true");
            assert_eq!(lemma.credit, RegistrationCredit::ModelLemma);
            assert!(lemma.op.is_empty());
            assert!(lemma.source_calls.is_empty());
            assert!(lemma.telemetry_ops.is_empty());
        },
    );
}

#[test]
fn vectors_registration_identity_needs_no_table_payload() {
    let spec = include_str!("fixtures/wxv.warrant");
    let binding_text = include_str!("fixtures/wxv.bindings");
    with_plan(spec, binding_text, |_, _, plan| {
        let tables: Vec<_> = plan
            .registrations
            .iter()
            .filter(|row| row.kind == "table")
            .collect();
        assert_eq!(
            tables.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            [
                "warrant/wxv/table/synthetic_digests",
                "warrant/wxv/table/synthetic_results"
            ]
        );
        assert!(tables
            .iter()
            .all(|row| row.credit == RegistrationCredit::Subject));
        assert!(tables.iter().all(|row| !row.source_calls.is_empty()));
    });
}

#[test]
fn wx_f_driver_rows_are_diagnostic_and_not_positive_calls() {
    let spec = r#"warrant t v1
  op digest_chunks(chunks: List<Bytes>) -> Bytes<20>
  labels digest_chunks:
    chunks public
  claim digest_agrees:
    forall chunks: List<Bytes>. digest_chunks(chunks) == digest_chunks(chunks)
"#;
    let bindings = r#"package d171_driver
revision 0.1.0
spec code/specs/t.warrant
output code/packages/rust/d171_driver/tests/generated/t.rs
seed 1
property_cases 10
fuzz_iterations 10
negctl_fuzz_iterations 10
exhaustive_budget 400000
op digest_chunks driver faults=drop-last-chunk,reorder-chunks,duplicate-last-chunk,early-finish,reset-per-step
driver digest_chunks state=d171_driver::Digest new=new() drive=chunks step=update(mut,elem:bytes) finish=sum1(ref)->bytes result=finish
"#;
    with_plan(spec, bindings, |_, _, plan| {
        let drivers: Vec<_> = plan
            .registrations
            .iter()
            .filter(|row| row.credit == RegistrationCredit::DriverDiagnostic)
            .collect();
        assert!(!drivers.is_empty());
        assert!(drivers.iter().all(|row| row.kind == "driver"));
        assert!(drivers.iter().all(|row| row.source_calls.is_empty()));
        assert!(drivers.iter().all(|row| row.telemetry_ops.is_empty()));
    });
}
