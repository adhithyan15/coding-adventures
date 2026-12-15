//! VER04y section 2 / slice 2: the lane gate of `profile machine`.
//!
//! VER04w 9 gates `profile hardware` to the Rust hardware lane; VER04y extends the same
//! gate, entry for entry, to `profile machine`, with the same sentence naming the new
//! profile:
//!
//! ```text
//! W0809 unsupported in this lane: this document uses the `machine` profile, which only the Rust lane implements (lane: rust-check)
//! ```
//!
//! ```text
//!   entry                                   lane id          result
//!   --------------------------------------  ---------------  ---------------
//!   parse_document                          rust-parse       W0809
//!   check_warrant / Checker::check          rust-check       W0809
//!   Evaluator::new(..).eval                 rust-eval        W0809
//!   compile_rust_l0_harness / to_tfv        rust-l0          W0809
//!   evidence generators and planner         rust-evidence    W0809
//!   corpus::generate_corpus                 corpus-v1        W0809
//!   DomainEnv                               rust-domain      W0809
//!   validate_realizations                   realizes-binding W0809 (any offered machine module)
//!   parse_hardware_document / check_hardware / Evaluator::new_hardware   accept
//! ```
//!
//! `tests/hardware_lane_gate.rs` drives the same table for `profile hardware`; the
//! two files share one set of lane ids and must stay in step.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use coding_adventures_warrant_grammar::binding::{
    parse_evidence_bindings, validate_realizations, BindingManifest, ModelModule,
};
use coding_adventures_warrant_grammar::checker::{
    check_hardware, check_warrant, check_warrant_with_limits, Checker, CheckerErrorKind,
    CheckerLimits, DiagnosticCode as CheckDiag,
};
use coding_adventures_warrant_grammar::codegen::{
    classify_claims, compile_rust_l0_harness, compile_warrant_to_tfv, extract_claim_cases,
    extract_example_case, CodegenError, CodegenErrorKind, CodegenLimits, DiagnosticCode as GenDiag,
    EvalValue, Evaluator, RustL0Options,
};
use coding_adventures_warrant_grammar::corpus::generate_corpus;
use coding_adventures_warrant_grammar::evidence::state_roles::EvidenceSourceContext;
use coding_adventures_warrant_grammar::evidence::{
    compile_rust_evidence_harness, generate_evidence_harness, load_document_tables,
    plan_evidence_registrations, EvidenceOptions,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, refuse_in_lane, Declaration, Lane, LaneRefusal,
    ParserError, ParserErrorKind, ParserLimits, Profile, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const LANE_REFUSAL: &str =
    include_str!("../../../../specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant");

/// VER04y 2, word for word.
fn text(lane: &str) -> String {
    format!(
        "W0809 unsupported in this lane: this document uses the `machine` profile, \
         which only the Rust lane implements (lane: {lane})"
    )
}

fn with_machine<R>(src: &str, f: impl FnOnce(&WarrantFile<'_>, &SourceDocument<'_>) -> R) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect("parse");
    assert_eq!(file.profile, Profile::Machine);
    f(&file, &doc)
}

fn expect_codegen(err: CodegenError, lane: &str) {
    assert_eq!(err.code, GenDiag::W0809, "{err}");
    assert!(
        matches!(&err.kind, CodegenErrorKind::UnsupportedLaneFor(l, Profile::Machine) if l.id() == lane),
        "{err:?}"
    );
    assert_eq!(err.to_string(), text(lane));
}

// ---- the entries that accept -----------------------------------------------------------

#[test]
fn the_hardware_entries_accept_a_machine_document_by_reading_its_profile() {
    with_machine(LANE_REFUSAL, |file, _| {
        let checked = check_hardware(file).expect("check_hardware accepts");
        assert_eq!(checked.module_name, "lane_refusal");
        let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
        let Some(Declaration::Example(ex)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Example(_)))
        else {
            panic!("the fixture has an example");
        };
        assert_eq!(
            ev.eval(&ex.body, &HashMap::new()).expect("eval accepts"),
            EvalValue::Bool(true)
        );
    });
}

#[test]
fn the_machine_gate_adds_no_parameter_the_entries_read_the_profile() {
    // The same text through the same function: the hardware and the machine header both
    // parse, and the result differs only in `profile` (VER04y M7).
    let hw = LANE_REFUSAL.replace("profile machine", "profile hardware");
    let a = with_machine(LANE_REFUSAL, |f, _| (f.profile, f.declarations.len()));
    let doc = SourceDocument::admit(hw.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let b = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
    assert_eq!((Profile::Machine, b.declarations.len()), a);
    assert_eq!(b.profile, Profile::Hardware);
}

// ---- parser ----------------------------------------------------------------------------

#[test]
fn parse_document_refuses_a_machine_document_with_the_exact_text() {
    let doc = SourceDocument::admit(LANE_REFUSAL.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e: ParserError = parse_document(&layout, &doc, ParserLimits::default()).expect_err("no");
    assert_eq!(e.code(), "W0809");
    assert_eq!(e.kind(), ParserErrorKind::UnsupportedLane);
    assert_eq!(e.lane(), Some(Lane::RustParse));
    assert_eq!(e.refused_profile(), Some(Profile::Machine));
    assert_eq!(e.to_string(), text("rust-parse"));
}

#[test]
fn the_hardware_refusal_text_is_unchanged() {
    let src = "warrant m v1 profile hardware\n  model f(a: Bool) -> Bool = a\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_document(&layout, &doc, ParserLimits::default()).expect_err("no");
    assert_eq!(e.refused_profile(), Some(Profile::Hardware));
    assert_eq!(
        e.to_string(),
        "W0809 unsupported in this lane: this document uses the `hardware` profile, \
         which only the Rust lane implements (lane: rust-parse)"
    );
}

#[test]
fn the_gate_runs_on_the_header_so_a_broken_machine_body_is_still_w0809() {
    // The refusal does not wait for the body: even a `machine` block that would be
    // W0815 is never read by the ordinary entry.
    let src = "warrant m v1 profile machine\n  machine M:\n    flavour S\n  refines\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_document(&layout, &doc, ParserLimits::default()).expect_err("refused");
    assert_eq!(e.code(), "W0809");
}

// ---- checker ---------------------------------------------------------------------------

#[test]
fn check_warrant_refuses_a_machine_file_obtained_any_other_way() {
    with_machine(LANE_REFUSAL, |file, _| {
        let e = check_warrant(file).expect_err("refused");
        assert_eq!(e.code, CheckDiag::W0809);
        assert!(matches!(
            e.kind,
            CheckerErrorKind::UnsupportedLaneFor(Lane::RustCheck, Profile::Machine)
        ));
        assert_eq!(e.to_string(), text("rust-check"));
        let e = check_warrant_with_limits(file, CheckerLimits::default()).expect_err("refused");
        assert_eq!(e.to_string(), text("rust-check"));
        let e = Checker::new(file, CheckerLimits::default())
            .check()
            .expect_err("refused");
        assert_eq!(e.to_string(), text("rust-check"));
    });
}

#[test]
fn a_pure_file_relabelled_machine_is_refused_by_the_ordinary_checker() {
    let src = "warrant m v1\n  model f(a: Bool) -> Bool = a\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    check_warrant(&file).expect("pure checks");
    file.profile = Profile::Machine;
    assert_eq!(
        check_warrant(&file).unwrap_err().to_string(),
        text("rust-check")
    );
    assert!(check_hardware(&file).is_ok());
    // A machine file whose version is not v1 is W0801, as for hardware.
    file.version = coding_adventures_warrant_grammar::parser::Version::V0;
    assert_eq!(check_hardware(&file).unwrap_err().code, CheckDiag::W0801);
}

#[test]
fn check_hardware_applies_the_hardware_restrictions_to_a_machine_ast() {
    // `op`, a float type and the five reserved names are refused in a machine document
    // exactly as in a hardware one (W0810), even in an AST the parser did not read.
    for body in [
        "op f(a: Bool) -> Bool",
        "model f(a: F32) -> F32 = a",
        "model extract(a: Bool) -> Bool = a",
        "model f(zext: Bool) -> Bool = zext",
    ] {
        let src = format!("warrant m v1\n  {body}\n");
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        file.profile = Profile::Machine;
        let e = check_hardware(&file).expect_err(body);
        assert_eq!(e.code, CheckDiag::W0810, "{body}: {e}");
    }
}

#[test]
fn a_bits_type_checks_in_a_machine_document_and_is_w0808_out_of_profile() {
    let src = "warrant m v1 profile machine\n  model f(a: Bits<4>) -> Bits<4> = a\n";
    with_machine(src, |file, _| {
        check_hardware(file).expect("Bits is admitted");
        let mut file = file.clone();
        file.profile = Profile::Pure;
        assert_eq!(check_warrant(&file).unwrap_err().code, CheckDiag::W0808);
    });
}

// ---- the domain resolver ---------------------------------------------------------------

#[test]
fn the_domain_resolver_refuses_a_machine_file() {
    use coding_adventures_warrant_grammar::domain::{op_post_slot, resolve_binders, DomainEnv};
    with_machine(LANE_REFUSAL, |file, _| {
        let env = DomainEnv::new(file);
        let Some(Declaration::Model(m)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Model(_)))
        else {
            panic!("model")
        };
        let e = env
            .domain_of_type(&m.params[0].param_type, m.span)
            .expect_err("refused");
        expect_codegen(e, "rust-domain");
        let e = resolve_binders(&env, &m.params, None, 1_000, "f", m.span)
            .map(|_| ())
            .expect_err("refused");
        expect_codegen(e, "rust-domain");
        let e = op_post_slot(&env, file, "f")
            .map(|_| ())
            .expect_err("refused");
        expect_codegen(e, "rust-evidence");
    });
}

// ---- the realizes binding: W0809, named or not (VER04w 9.2/9.3, VER04y 2) --------------

fn realizes_with(named: bool) -> coding_adventures_warrant_grammar::checker::CheckerError {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../specs/fixtures/warrant-profile-algorithm-v1");
    let ops_src = std::fs::read_to_string(dir.join("bind-ops.warrant")).unwrap();
    let model_src = std::fs::read_to_string(dir.join("bind-model.warrant")).unwrap();
    let ops_doc = SourceDocument::admit(ops_src.as_bytes(), SourceLimits::default()).unwrap();
    let ops_layout = capture_layout(&ops_doc, LayoutLimits::default()).unwrap();
    let ops_file = parse_document(&ops_layout, &ops_doc, ParserLimits::default()).unwrap();
    let ops = check_warrant(&ops_file).unwrap();
    let doc = SourceDocument::admit(model_src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut mfile = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let mchecked = check_warrant(&mfile).unwrap();
    mfile.profile = Profile::Machine;
    let m = ModelModule::new(&mfile, &mchecked);
    let mut r = BTreeMap::new();
    if named {
        r.insert(
            "nand_gate".to_string(),
            coding_adventures_warrant_grammar::binding::Realization {
                module: "logic_gates_model".into(),
                model: "nand_gate".into(),
                embedding: "int-by-value".into(),
                panic_messages: Vec::new(),
            },
        );
    }
    validate_realizations(&ops, &r, &[m]).expect_err("refused")
}

#[test]
fn an_offered_machine_module_is_refused_by_the_realizes_binding_with_w0809() {
    for named in [true, false] {
        let e = realizes_with(named);
        assert_eq!(e.code, CheckDiag::W0809, "named={named}: {e}");
        let text = e.to_string();
        assert!(text.contains("`machine` profile"), "{text}");
        assert!(text.contains("(lane: realizes-binding)"), "{text}");
    }
}

// ---- evaluator and generators -----------------------------------------------------------

#[test]
fn an_evaluator_built_by_new_refuses_and_no_example_case_is_yielded() {
    with_machine(LANE_REFUSAL, |file, _| {
        let ex = file
            .declarations
            .iter()
            .find_map(|d| match d {
                Declaration::Example(e) => Some(e),
                _ => None,
            })
            .unwrap();
        let mut ev = Evaluator::new(file, CodegenLimits::default());
        for _ in 0..2 {
            expect_codegen(
                ev.eval(&ex.body, &HashMap::new()).expect_err("refused"),
                "rust-eval",
            );
        }
        assert_eq!((ev.work_used(), ev.data_used()), (0, 0));
        for mut ev in [
            Evaluator::new_hardware(file, CodegenLimits::default()),
            Evaluator::new(file, CodegenLimits::default()),
        ] {
            expect_codegen(
                extract_example_case(ex.name, &ex.body, &mut ev).expect_err("refused"),
                "rust-l0",
            );
        }
    });
}

const BINDINGS: &str = "package gate\nrevision r1\nspec lane-refusal.warrant\noutput out.rs\n\
                        seed 1\nproperty_cases 1\nfuzz_iterations 1\nnegctl_fuzz_iterations 1\n\
                        op f export=f faults=always_true\n";

#[test]
fn every_generator_refuses_a_machine_document_with_its_own_lane() {
    with_machine(LANE_REFUSAL, |file, doc| {
        let checked = check_hardware(file).unwrap();
        let bindings = parse_evidence_bindings(BINDINGS).unwrap();
        let b = &bindings;
        let opts = EvidenceOptions {
            package_crate: b.manifest.package.clone(),
            spec_path: b.spec.clone(),
            spec_sha256: "0".repeat(64),
            seed: b.seed,
            property_cases: b.property_cases,
            fuzz_iterations: b.fuzz_iterations,
            negctl_fuzz_iterations: b.negctl_fuzz_iterations,
            exhaustive_budget: b.exhaustive_budget,
            arg_types: b.arg_types.clone(),
            hosts: Default::default(),
        };
        let manifest = BindingManifest {
            package: "gate".into(),
            revision: "r1".into(),
            bindings: BTreeMap::new(),
        };
        let l0 = RustL0Options {
            package_crate: "gate".into(),
            spec_path: "lane-refusal.warrant".into(),
        };
        expect_codegen(
            compile_warrant_to_tfv(file, CodegenLimits::default()).unwrap_err(),
            "rust-l0",
        );
        expect_codegen(
            compile_rust_l0_harness(file, &checked, &manifest, &l0).unwrap_err(),
            "rust-l0",
        );
        expect_codegen(
            compile_rust_evidence_harness(file, &checked, b, &opts).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            generate_evidence_harness(file, &b.manifest, &opts).unwrap_err(),
            "rust-evidence",
        );
        let ctx = EvidenceSourceContext {
            warrant: doc,
            bindings: BINDINGS.as_bytes(),
        };
        expect_codegen(
            plan_evidence_registrations(file, &checked, b, &opts, ctx).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            load_document_tables(file, Path::new(".")).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(classify_claims(file).unwrap_err(), "rust-evidence");
        expect_codegen(extract_claim_cases(file).unwrap_err(), "rust-evidence");
        let e = coding_adventures_warrant_grammar::driver::validate_driver_consistency(file, b)
            .unwrap_err();
        assert_eq!(e.code, CheckDiag::W0809);
        assert_eq!(e.to_string(), text("rust-evidence"));
        let e = generate_corpus(file, LANE_REFUSAL.as_bytes()).unwrap_err();
        assert_eq!(e.to_string(), text("corpus-v1"));
    });
}

#[test]
fn refuse_in_lane_names_the_machine_profile_for_every_lane() {
    with_machine(LANE_REFUSAL, |file, _| {
        for lane in Lane::ALL {
            let r: LaneRefusal = refuse_in_lane(file, lane).expect_err("refused");
            assert_eq!((r.lane, r.profile), (lane, Profile::Machine));
            assert_eq!(r.code(), "W0809");
            assert_eq!(r.to_string(), text(lane.id()));
        }
    });
    // A non-gated profile never refuses; a profile that is not Machine prints `hardware`.
    assert!(Profile::Machine.is_hardware_family() && Profile::Hardware.is_hardware_family());
    assert!(!Profile::Pure.is_hardware_family() && !Profile::Algorithm.is_hardware_family());
    let r = LaneRefusal {
        lane: Lane::RustCheck,
        profile: Profile::Pure,
    };
    assert!(r.to_string().contains("`hardware`"));
}

#[test]
fn pure_and_algorithm_documents_still_pass_every_ordinary_entry() {
    for src in [
        "warrant m v1\n  model machine(a: Bool) -> Bool = a\n  example e:\n    machine(true) == true\n",
        "warrant m v1 profile algorithm\n  model refines(a: Bool) -> Bool = a\n  example e:\n    refines(true) == true\n",
    ] {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        check_warrant(&file).expect("checks");
        for lane in Lane::ALL {
            assert!(refuse_in_lane(&file, lane).is_ok());
        }
    }
}
