//! D171a checks the complete static registration roster independently of TFV
//! payload loading. Table identities are derived from the checked Warrant AST.

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::{parse_evidence_bindings, EvidenceBindingFile};
use coding_adventures_warrant_grammar::checker::{check_warrant, CheckedWarrantModule};
use coding_adventures_warrant_grammar::evidence::state_roles::EvidenceSourceContext;
use coding_adventures_warrant_grammar::evidence::{
    compile_rust_evidence_harness_with_source_context, plan_evidence_registrations,
    EvidenceOptions, EvidenceRegistrationPlan, RegistrationCredit, TableSet,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits, WarrantFile};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
use std::fmt::Write as _;

fn with_plan<R>(
    spec: &str,
    binding_text: &str,
    run: impl FnOnce(
        &SourceDocument<'_>,
        &WarrantFile<'_>,
        &CheckedWarrantModule,
        &EvidenceBindingFile,
        &EvidenceRegistrationPlan,
    ) -> R,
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
    let plan = plan_evidence_registrations(
        &file,
        &checked,
        &bindings,
        &options,
        EvidenceSourceContext {
            warrant: &source,
            bindings: binding_text.as_bytes(),
        },
    )
    .expect("registration plan");
    run(&source, &file, &checked, &bindings, &plan)
}

fn row<'a>(
    plan: &'a EvidenceRegistrationPlan,
    id: &str,
) -> &'a coding_adventures_warrant_grammar::evidence::PlannedRegistration {
    plan.registrations()
        .iter()
        .find(|row| row.id() == id)
        .unwrap_or_else(|| panic!("missing registration {id}"))
}

fn names<'a>(plan: &'a EvidenceRegistrationPlan, indexes: &[u32]) -> Vec<&'a str> {
    indexes
        .iter()
        .map(|index| plan.operation_names()[*index as usize].as_str())
        .collect()
}

fn assert_fault_refusal(spec: &str, binding_text: &str, expected_reason: &str) {
    let source = SourceDocument::admit(spec.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &source, ParserLimits::default()).expect("parse");
    let checked = check_warrant(&file).expect("checked Warrant");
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
    let context = EvidenceSourceContext {
        warrant: &source,
        bindings: binding_text.as_bytes(),
    };
    let planner = plan_evidence_registrations(&file, &checked, &bindings, &options, context)
        .expect_err("the static registration plan accepted an inapplicable fault");
    let producer = compile_rust_evidence_harness_with_source_context(
        &file,
        &checked,
        &bindings,
        &options,
        &TableSet::NONE,
        context,
    )
    .expect_err("the Rust producer accepted an inapplicable fault");
    assert_eq!(planner.kind, producer.kind);
    assert_eq!(planner.code, producer.code);
    assert!(
        format!("{:?}", planner.kind).contains(expected_reason),
        "{planner:?}"
    );
}

#[test]
fn complete_call_set_is_separate_from_filtered_role_telemetry() {
    let spec = include_str!("fixtures/b2_roles.warrant");
    let binding_text = include_str!("fixtures/b2_roles.bindings");
    with_plan(spec, binding_text, |_, _, _, _, plan| {
        assert!(plan.state_role_plan().is_some());
        assert_eq!(plan.operation_names(), ["start", "advance", "marker"]);

        let dead_branch = row(
            plan,
            "warrant/b2_roles/example/advance_dead_branch_with_ordinary_call",
        );
        assert_eq!(
            names(plan, plan.source_calls(dead_branch).unwrap()),
            ["advance", "marker"]
        );
        assert_eq!(
            names(plan, plan.telemetry_ops(dead_branch).unwrap()),
            ["advance"]
        );
        assert_eq!(dead_branch.credit(), RegistrationCredit::Subject);

        let unroled = row(plan, "warrant/b2_roles/example/marker_empty_role_roster");
        assert_eq!(names(plan, plan.source_calls(unroled).unwrap()), ["marker"]);
        assert!(plan.telemetry_ops(unroled).unwrap().is_empty());

        let model_claim = row(
            plan,
            "warrant/b2_roles/exhaustive/advance_antecedent_unavailable",
        );
        assert_eq!(
            names(plan, plan.source_calls(model_claim).unwrap()),
            ["advance"]
        );
        assert_eq!(
            names(plan, plan.telemetry_ops(model_claim).unwrap()),
            ["advance"]
        );
    });
}

#[test]
fn model_lemmas_are_registered_without_subject_credit() {
    with_plan(
        include_str!("fixtures/v9_lemmas.warrant"),
        include_str!("fixtures/v9_lemmas.bindings"),
        |_, _, _, _, plan| {
            assert!(plan.state_role_plan().is_none());
            let lemma = row(plan, "warrant/v9_lemmas/lemma/closed_true");
            assert_eq!(lemma.kind(), "lemma");
            assert_eq!(lemma.claim(), "closed_true");
            assert_eq!(lemma.credit(), RegistrationCredit::ModelLemma);
            assert!(lemma.op().is_empty());
            assert!(plan.source_calls(lemma).unwrap().is_empty());
            assert!(plan.telemetry_ops(lemma).unwrap().is_empty());
        },
    );
}

#[test]
fn vectors_registration_identity_needs_no_table_payload() {
    let spec = include_str!("fixtures/wxv.warrant");
    let binding_text = include_str!("fixtures/wxv.bindings");
    with_plan(spec, binding_text, |_, _, _, _, plan| {
        let tables: Vec<_> = plan
            .registrations()
            .iter()
            .filter(|row| row.kind() == "table")
            .collect();
        assert_eq!(
            tables.iter().map(|row| row.id()).collect::<Vec<_>>(),
            [
                "warrant/wxv/table/synthetic_digests",
                "warrant/wxv/table/synthetic_results"
            ]
        );
        assert!(tables
            .iter()
            .all(|row| row.credit() == RegistrationCredit::Subject));
        assert!(tables
            .iter()
            .all(|row| !plan.source_calls(row).unwrap().is_empty()));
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
    assert_fault_refusal(
        spec,
        &bindings.replace("reset-per-step\n", "reset-per-step,invert\n"),
        "not a driver-operation fault",
    );
    with_plan(spec, bindings, |_, _, _, _, plan| {
        let drivers: Vec<_> = plan
            .registrations()
            .iter()
            .filter(|row| row.credit() == RegistrationCredit::DriverDiagnostic)
            .collect();
        assert!(!drivers.is_empty());
        assert!(drivers.iter().all(|row| row.kind() == "driver"));
        assert!(drivers
            .iter()
            .all(|row| plan.source_calls(row).unwrap().is_empty()));
        assert!(drivers
            .iter()
            .all(|row| plan.telemetry_ops(row).unwrap().is_empty()));
    });
}

#[test]
fn planner_rejects_tuple_only_fault_on_scalar_shape() {
    let bad_bindings = include_str!("fixtures/v9_lemmas.bindings")
        .replace("faults=saturate-add", "faults=tuple1-field-flip");
    assert_fault_refusal(
        include_str!("fixtures/v9_lemmas.warrant"),
        &bad_bindings,
        "composite-adapter operation",
    );
}

#[test]
fn planner_and_emitter_reject_invalid_selectors_on_fixed_adapters() {
    let spec = include_str!("../../../../specs/ct-compare.warrant");
    let binding = include_str!("../../ct-compare/evidence.bindings");
    for (fault, reason) in [
        ("invertr", "unknown fault `invertr` for `eq`"),
        (
            "swap-choice",
            "fault `swap-choice` does not apply to fixed adapter `eq`",
        ),
    ] {
        let bad = binding.replacen("ct_eq faults=invert", &format!("ct_eq faults={fault}"), 1);
        assert_fault_refusal(spec, &bad, reason);
    }
    // Missing normalization is the operation error even if the binding also
    // has a misspelled fault.
    let no_normalization = binding.replace(
        "fresh error=CT_SELECT_LENGTH_MISMATCH faults=swap-choice",
        "fresh faults=invertr",
    );
    assert_fault_refusal(spec, &no_normalization, "no error normalization");
}

#[test]
fn planner_and_emitter_use_typed_fault_eligibility() {
    let b2 = include_str!("fixtures/b2_roles.bindings");
    for (binding, reason) in [
        (
            b2.replace(
                "op marker export=marker args=u8 ret=State faults=record-change",
                "op marker export=marker args=u8 ret=State faults=tuple1-field-flip",
            ),
            "does not apply to the result type",
        ),
        (
            b2.replace(
                "tuple1-field-flip,drop-state-update",
                "tuple1-field-flip-last,drop-state-update",
            ),
            "does not apply to the result type",
        ),
        (
            b2.replace(
                "tuple1-field-flip,drop-state-update",
                "ignore-limit,drop-state-update",
            ),
            "does not apply to the result type",
        ),
    ] {
        assert_fault_refusal(include_str!("fixtures/b2_roles.warrant"), &binding, reason);
    }
    let inout = include_str!("fixtures/wxg.bindings").replace(
        "flag:bool faults=stale-post",
        "flag:bool faults=skip-last-write",
    );
    assert_fault_refusal(
        include_str!("fixtures/wxg.warrant"),
        &inout,
        "does not apply to the inout parameters",
    );
    let unsigned = include_str!("fixtures/v9_lemmas.bindings")
        .replace("faults=saturate-add", "faults=sign-confuse");
    assert_fault_refusal(
        include_str!("fixtures/v9_lemmas.warrant"),
        &unsigned,
        "needs a signed argument",
    );
}

#[test]
fn planner_rejects_foreign_source_context_without_panicking() {
    with_plan(
        include_str!("fixtures/v9_lemmas.warrant"),
        include_str!("fixtures/v9_lemmas.bindings"),
        |source, file, checked, bindings, _| {
            let foreign = SourceDocument::admit(
                b"warrant foreign v1\n  op unused(a: U8, b: U8) -> U8\n",
                SourceLimits::default(),
            )
            .expect("foreign source");
            let options = EvidenceOptions {
                package_crate: bindings.manifest.package.clone(),
                spec_path: bindings.spec.clone(),
                spec_sha256: sha256_hex(source.original().as_bytes()),
                seed: bindings.seed,
                property_cases: bindings.property_cases,
                fuzz_iterations: bindings.fuzz_iterations,
                negctl_fuzz_iterations: bindings.negctl_fuzz_iterations,
                exhaustive_budget: bindings.exhaustive_budget,
                arg_types: bindings.arg_types.clone(),
                hosts: bindings.hosts.clone(),
            };
            let result = plan_evidence_registrations(
                file,
                checked,
                bindings,
                &options,
                EvidenceSourceContext {
                    warrant: &foreign,
                    bindings: include_str!("fixtures/v9_lemmas.bindings").as_bytes(),
                },
            );
            assert!(result.is_err());

            let result = plan_evidence_registrations(
                file,
                checked,
                bindings,
                &options,
                EvidenceSourceContext {
                    warrant: source,
                    bindings: b"not a valid binding snapshot\n",
                },
            );
            assert!(result.is_err());

            let other_source = SourceDocument::admit(
                b"warrant other v1\n  op different() -> Bool\n  claim different_claim:\n    different() == different()\n",
                SourceLimits::default(),
            )
            .expect("other source");
            let other_layout =
                capture_layout(&other_source, LayoutLimits::default()).expect("layout");
            let other_file = parse_document(&other_layout, &other_source, ParserLimits::default())
                .expect("parse");
            let other_checked = check_warrant(&other_file).expect("check");
            let result = plan_evidence_registrations(
                file,
                &other_checked,
                bindings,
                &options,
                EvidenceSourceContext {
                    warrant: source,
                    bindings: include_str!("fixtures/v9_lemmas.bindings").as_bytes(),
                },
            );
            assert!(result.is_err());
        },
    );
}

#[test]
fn sparse_registration_work_grows_with_edges_not_operation_product() {
    fn source_and_bindings(count: usize) -> (String, String) {
        let mut spec = String::from("warrant sparse v1\n");
        let mut bindings = String::from(
            "package d171_sparse\nrevision 0.1.0\nspec code/specs/sparse.warrant\noutput code/packages/rust/d171_sparse/tests/generated/evidence.rs\nseed 1\nproperty_cases 10\nfuzz_iterations 10\nnegctl_fuzz_iterations 10\nexhaustive_budget 400000\n",
        );
        for index in 0..count {
            let _ = writeln!(spec, "  op op{index}(x: U8, y: U8) -> U8");
            let _ = writeln!(spec, "  labels op{index}:");
            let _ = writeln!(spec, "    x public");
            let _ = writeln!(spec, "    y public");
            let _ = writeln!(spec, "  example ex{index}:");
            let _ = writeln!(spec, "    op{index}(0u8, 0u8) == 0u8");
            let _ = writeln!(spec, "  claim c{index}:");
            let _ = writeln!(spec, "    forall x: U8. forall y: U8. op{index}(x, y) == x");
            let _ = writeln!(
                bindings,
                "op op{index} export=op{index} args=u8,u8 ret=u8 faults=saturate-add"
            );
        }
        (spec, bindings)
    }

    let (small_spec, small_bindings) = source_and_bindings(8);
    let small_work = with_plan(&small_spec, &small_bindings, |_, _, _, _, plan| {
        plan.work_units()
    });
    let (large_spec, large_bindings) = source_and_bindings(16);
    let large_work = with_plan(&large_spec, &large_bindings, |_, _, _, _, plan| {
        plan.work_units()
    });
    assert!(
        large_work <= small_work * 3,
        "work grew superlinearly: {small_work} -> {large_work}"
    );
}
