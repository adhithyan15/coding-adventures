//! VER04w section 9 / slice 2: the lane gate of the hardware profile.
//!
//! A document that says `profile hardware` is understood by exactly one lane:
//! the explicit `_hardware` entry points.  Every other public entry that takes a
//! document refuses it with `W0809`, and the refusal is the *default*: a forgotten
//! or future entry point refuses instead of accepting.  This file drives every
//! row of the VER04w 9.3 table that lives in this crate, with the one shared
//! fixture `lane-refusal.warrant` (VER04w 11), and checks the exact text of 9.2.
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
//!   parse_hardware_document / check_hardware / Evaluator::new_hardware   accept
//! ```

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use coding_adventures_warrant_grammar::binding::{parse_evidence_bindings, BindingManifest};
use coding_adventures_warrant_grammar::checker::{
    check_hardware, check_warrant, check_warrant_with_limits, Checker, CheckerErrorKind,
    CheckerLimits, DiagnosticCode as CheckDiag,
};
use coding_adventures_warrant_grammar::codegen::{
    classify_claims, compile_rust_l0_harness, compile_warrant_to_tfv, extract_claim_cases,
    CodegenError, CodegenErrorKind, CodegenLimits, DiagnosticCode as GenDiag, EvalValue, Evaluator,
    RustL0Options,
};
use coding_adventures_warrant_grammar::corpus::generate_corpus;
use coding_adventures_warrant_grammar::evidence::state_roles::EvidenceSourceContext;
use coding_adventures_warrant_grammar::evidence::{
    compile_rust_evidence_harness, compile_rust_evidence_harness_with_source_context,
    compile_rust_evidence_harness_with_tables, generate_evidence_harness,
    generate_evidence_harness_with_tables, load_document_tables, plan_evidence_registrations,
    EvidenceOptions, TableSet,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, refuse_in_lane, Declaration, Lane, LaneRefusal,
    ParserErrorKind, ParserLimits, Profile, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

/// The one fixture every lane test uses (VER04w 11).
const LANE_REFUSAL: &str =
    include_str!("../../../../specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant");

/// VER04w 9.2, word for word.
fn text(lane: &str) -> String {
    format!(
        "W0809 unsupported in this lane: this document uses the `hardware` profile, \
         which only the Rust lane implements (lane: {lane})"
    )
}

/// Parse `src` through the **hardware** entry (the only way to hold such a file).
fn with_hardware<R>(src: &str, f: impl FnOnce(&WarrantFile<'_>, &SourceDocument<'_>) -> R) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect("parse");
    assert_eq!(file.profile, Profile::Hardware);
    f(&file, &doc)
}

fn expect_codegen(err: CodegenError, lane: &str) {
    assert_eq!(err.code, GenDiag::W0809, "{err}");
    assert!(
        matches!(&err.kind, CodegenErrorKind::UnsupportedLane(l) if l.id() == lane),
        "{err:?}"
    );
    assert_eq!(err.to_string(), text(lane));
}

// ---- the entry points that accept ---------------------------------------------------------

#[test]
fn the_hardware_entries_accept_the_fixture() {
    with_hardware(LANE_REFUSAL, |file, _| {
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
        let v = ev.eval(&ex.body, &HashMap::new()).expect("eval accepts");
        assert_eq!(v, EvalValue::Bool(true));
    });
}

#[test]
fn the_hardware_parse_entry_also_accepts_the_other_profiles() {
    // The explicit entry is a superset: it is the *ordinary* entries that refuse.
    for src in [
        "warrant m v1\n  model f(a: Bool) -> Bool = a\n",
        "warrant m v1 profile algorithm\n  model f(a: Bool) -> Bool = a\n",
        "warrant m\n  error E = A\n",
    ] {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let a = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        let b = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
        assert_eq!(a, b, "{src}");
    }
}

// ---- parser -------------------------------------------------------------------------------

#[test]
fn parse_document_refuses_a_hardware_document_with_the_exact_text() {
    let doc = SourceDocument::admit(LANE_REFUSAL.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_document(&layout, &doc, ParserLimits::default()).expect_err("refused");
    assert_eq!(e.code(), "W0809");
    assert_eq!(e.kind(), ParserErrorKind::UnsupportedLane);
    assert_eq!(e.lane(), Some(Lane::RustParse));
    assert_eq!(e.to_string(), text("rust-parse"));
    // A refusal that is not W0809 carries no lane.
    let e = parse_document(&layout[..0], &doc, ParserLimits::default()).expect_err("empty");
    assert_eq!(e.lane(), None);
}

#[test]
fn the_gate_runs_on_the_header_so_a_broken_body_is_still_w0809() {
    // The refusal does not depend on the rest of the text being well formed, and no
    // work is spent on a body the lane will not read.
    let src = "warrant m v1 profile hardware\n  model Wide = Bits<17>\n  op f(\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_document(&layout, &doc, ParserLimits::default()).expect_err("refused");
    assert_eq!(e.code(), "W0809");
}

// ---- checker ------------------------------------------------------------------------------

#[test]
fn check_warrant_refuses_a_hardware_file_obtained_any_other_way() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let e = check_warrant(file).expect_err("refused");
        assert_eq!(e.code, CheckDiag::W0809);
        assert!(matches!(
            e.kind,
            CheckerErrorKind::UnsupportedLane(Lane::RustCheck)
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
fn a_pure_file_whose_profile_field_is_edited_is_refused_too() {
    // `WarrantFile::profile` is a public field.  The gate reads it at each entry, so an
    // AST edited after parsing is refused as well as one parsed with the hardware entry.
    let src = "warrant m v1\n  model f(a: Bool) -> Bool = a\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    check_warrant(&file).expect("pure checks");
    file.profile = Profile::Hardware;
    assert_eq!(
        check_warrant(&file).unwrap_err().to_string(),
        text("rust-check")
    );
    assert!(check_hardware(&file).is_ok());
}

/// Every construct the profile does not admit is refused by the checker itself
/// (VER04w 4.3, 3.6), for an AST that did not come from the guarded parser: take each
/// `neg-w0810-*` fixture, blank its `profile hardware` words so the ordinary parser reads
/// it, flip the profile field by hand, and ask `check_hardware`.
#[test]
fn check_hardware_refuses_every_unadmitted_construct_in_an_ast_it_did_not_parse() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../specs/fixtures/warrant-profile-hardware-v1");
    let mut refused = 0;
    let mut skipped = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("neg-w0810-") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        let blank = src.replace("profile hardware", &" ".repeat("profile hardware".len()));
        let doc = SourceDocument::admit(blank.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let Ok(mut file) = parse_document(&layout, &doc, ParserLimits::default()) else {
            skipped.push(name);
            continue;
        };
        file.profile = Profile::Hardware;
        let e = check_hardware(&file).expect_err(&name);
        assert_eq!(e.code, CheckDiag::W0810, "{name}: {e}");
        assert_eq!(e.code.to_string(), "W0810");
        refused += 1;
    }
    // A `vectors` table needs a pinned file next to the document, so the ordinary parser
    // cannot read this one text on its own; the parser fixture covers it.
    assert_eq!(skipped, ["neg-w0810-vectors.warrant"]);
    assert!(refused >= 19, "only {refused} fixtures reached the checker");
}

/// A reserved name (a quantifier binder or a pattern binder) or a float type hidden inside
/// each expression form the checker's walker descends into: the walker must find it.
#[test]
fn the_checker_walker_finds_a_banned_name_inside_every_expression_form() {
    let nested = "forall extract: Bool. extract == extract";
    let cases = [
        // Conditional: each of the three positions.
        format!("if ({nested}) then true else false"),
        format!("if true then ({nested}) else false"),
        format!("if true then true else ({nested})"),
        // Tuple, List, Project, Unary, Binary, Grouped, call arguments.
        format!("(({nested}), 1u8).0 == true"),
        format!("len([({nested})]) == 1"),
        format!("(1u8, ({nested})).1"),
        format!("not ({nested})"),
        format!("({nested}) and true"),
        format!("id(({nested}))"),
        // Match: the scrutinee, an arm body, and binder patterns.
        format!("match ({nested}) with true -> true | false -> false"),
        "match Some(1u8) with None -> true | Some(zext) -> true".to_string(),
        "match (1u8, 2u8) with (sext, _) -> true".to_string(),
        "match (1u8, 2u8) with (_, (bits, _)) -> true".to_string(),
        // A refinement on a quantifier binder.
        "forall a: U8 | (forall to_bits: Bool. to_bits == to_bits). a == a".to_string(),
        // A float in a quantifier binder.
        "forall a: F32. true".to_string(),
    ];
    let mut checked = 0;
    for body in cases {
        let src =
            format!("warrant m v1\n  model id(a: Bool) -> Bool = a\n  claim c:\n    {body}\n");
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let Ok(mut file) = parse_document(&layout, &doc, ParserLimits::default()) else {
            panic!("the case must parse as a pure document: {body}");
        };
        file.profile = Profile::Hardware;
        let e = check_hardware(&file).expect_err(&body);
        assert_eq!(e.code, CheckDiag::W0810, "{body}: {e}");
        checked += 1;
    }
    assert_eq!(checked, 15);
}

/// The walker's own depth cap (256 levels, W0602; lowered from 4,096 by #21525,
/// which a debug build overflowed a 2 MB stack at roughly 680 levels): a hand-built AST has no parser
/// limits, so a chain of `not not not ... e` can be as deep as memory allows.  The
/// walk must refuse it instead of following it down the stack.  The bottom of each
/// chain holds a reserved quantifier binder, so W0810 proves the walk reached the
/// bottom and W0602 proves it stopped at the cap.  Run on a thread with a large
/// stack so the test's own construction and drop are not what is measured.
#[test]
fn the_checker_walker_refuses_a_hand_built_chain_deeper_than_its_cap() {
    use coding_adventures_warrant_grammar::parser::{Expression, UnaryOp};
    fn hardware_file_with_chain(depth: usize) -> WarrantFile<'static> {
        let src: &'static str = "warrant m v1\n  model f(a: Bool) -> Bool = a\n  claim c:\n    forall extract: Bool. extract == extract\n";
        let doc = Box::leak(Box::new(
            SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap(),
        ));
        let layout = Box::leak(Box::new(
            capture_layout(doc, LayoutLimits::default()).unwrap(),
        ));
        let mut file = parse_document(layout, doc, ParserLimits::default()).unwrap();
        for d in &mut file.declarations {
            if let Declaration::Claim(c) = d {
                let mut e = c.body.clone();
                for _ in 0..depth {
                    e = Expression::Unary {
                        op: UnaryOp::Not,
                        operand: Box::new(e),
                        span: (0, 4),
                    };
                }
                c.body = e;
            }
        }
        file.profile = Profile::Hardware;
        file
    }
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(|| {
            // 200 levels of `not`: under the cap, the walk reaches the reserved binder.
            let e = check_hardware(&hardware_file_with_chain(200)).expect_err("refused");
            assert_eq!(e.code, CheckDiag::W0810, "{e}");
            // 100,000 levels: refused at the cap with W0602, before the binder.
            let e = check_hardware(&hardware_file_with_chain(100_000)).expect_err("refused");
            assert_eq!(e.code, CheckDiag::W0602, "{e}");
            assert!(matches!(e.kind, CheckerErrorKind::DepthBudgetExceeded));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn check_hardware_walks_the_rows_of_an_environment_assumption() {
    use coding_adventures_warrant_grammar::parser::{AssumptionsDecl, EnvironmentRow};
    let src = "warrant m v1\n  model f(a: Bool) -> Bool = a\n  claim c:\n    forall extract: Bool. extract == extract\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let Some(Declaration::Claim(c)) = file
        .declarations
        .iter()
        .find(|d| matches!(d, Declaration::Claim(_)))
    else {
        panic!("claim")
    };
    let expr = c.body.clone();
    // The claim itself holds the reserved binder; drop it, keeping only the row.
    file.declarations
        .retain(|d| !matches!(d, Declaration::Claim(_)));
    file.profile = Profile::Hardware;
    check_hardware(&file).expect("clean without the row");
    file.declarations
        .push(Declaration::Assumptions(AssumptionsDecl::Environment {
            rows: vec![EnvironmentRow {
                name: "e",
                expr,
                span: (3, 9),
            }],
            span: (3, 9),
        }));
    let e = check_hardware(&file).expect_err("refused");
    assert_eq!(e.code, CheckDiag::W0810);
}

#[test]
fn a_hardware_model_on_offer_refuses_validate_realizations_even_if_unnamed() {
    use coding_adventures_warrant_grammar::binding::{validate_realizations, ModelModule};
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
    mfile.profile = Profile::Hardware;
    let m = ModelModule::new(&mfile, &mchecked);
    // No realization names it, and the call is refused all the same.
    let e = validate_realizations(&ops, &BTreeMap::new(), &[m]).expect_err("refused");
    assert_eq!(e.code, CheckDiag::W0809);
    assert_eq!(e.to_string(), text("realizes-binding"));
}

#[test]
fn check_hardware_refuses_a_hand_built_vectors_table() {
    use coding_adventures_warrant_grammar::parser::VectorsDecl;
    let src = "warrant m v1\n  model f(a: Bool) -> Bool = a\n  example e:\n    f(true) == true\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let Some(Declaration::Example(ex)) = file
        .declarations
        .iter()
        .find(|d| matches!(d, Declaration::Example(_)))
    else {
        panic!("example")
    };
    let holds = ex.body.clone();
    file.declarations.push(Declaration::Vectors(VectorsDecl {
        name: "t",
        source: "x",
        sha256: "0000000000000000000000000000000000000000000000000000000000000000",
        rows: 1,
        columns: Vec::new(),
        holds,
        span: (3, 9),
    }));
    file.profile = Profile::Hardware;
    let e = check_hardware(&file).expect_err("refused");
    assert_eq!((e.code, e.span), (CheckDiag::W0810, (3, 9)));
}

#[test]
fn check_hardware_admits_names_that_only_look_reserved_and_the_unreserved_forms() {
    for src in [
        "warrant m v1 profile hardware\n  model extracted(a: Bool) -> Bool = a\n",
        "warrant m v1 profile hardware\n  error E = A | B\n  record R(extract: Bool)\n",
    ] {
        with_hardware(src, |file, _| {
            check_hardware(file).expect(src);
        });
    }
}

/// `warrant m v1 profile hardware extra` is not a hardware document to the ordinary
/// parser: it fails with W0801 (a bad `profile` clause) before the gate can answer
/// W0809, and it is refused all the same (VER04w 9.1).
#[test]
fn an_extra_word_after_the_profile_clause_is_w0801_through_the_ordinary_entry() {
    let src = "warrant m v1 profile hardware extra\n  model f(a: Bool) -> Bool = a\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_document(&layout, &doc, ParserLimits::default()).expect_err("refused");
    assert_eq!(e.code(), "W0801");
}

// ---- the domain resolver (VER04w 9.1, blocker B1) ------------------------------------------

#[test]
fn the_domain_resolver_records_the_refusal_and_returns_it_from_every_fallible_call() {
    use coding_adventures_warrant_grammar::domain::{op_post_slot, resolve_binders, DomainEnv};
    with_hardware(LANE_REFUSAL, |file, _| {
        let env = DomainEnv::new(file);
        let Some(Declaration::Model(m)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Model(_)))
        else {
            panic!("model")
        };
        for _ in 0..2 {
            let e = env
                .domain_of_type(&m.params[0].param_type, m.span)
                .expect_err("refused");
            expect_codegen(e, "rust-domain");
            let e = resolve_binders(&env, &m.params, None, 1_000, "f", m.span)
                .map(|_| ())
                .expect_err("refused");
            expect_codegen(e, "rust-domain");
        }
        // The post-slot resolver has its own guard (lane rust-evidence): it must refuse
        // a hardware file even when the environment is handed in by a caller.
        let e = op_post_slot(&env, file, "f")
            .map(|_| ())
            .expect_err("refused");
        expect_codegen(e, "rust-evidence");
        // A caller that pairs the hardware environment with a *pure* file is refused
        // too: the guard checks the environment's recorded refusal as well.
        let src = "warrant m v1\n  model f(a: Bool) -> Bool = a\n";
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let pure = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        let e = op_post_slot(&env, &pure, "f")
            .map(|_| ())
            .expect_err("refused");
        expect_codegen(e, "rust-domain");
    });
    // The same calls on a pure document still work.
    let src = "warrant m v1\n  model f(a: Bool) -> Bool = a\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let env = DomainEnv::new(&file);
    let Declaration::Model(m) = &file.declarations[0] else {
        panic!()
    };
    assert!(resolve_binders(&env, &m.params, None, 1_000, "f", m.span).is_ok());
    assert!(op_post_slot(&env, &file, "f").is_ok());
}

// ---- infallible helpers that take a document ----------------------------------------------

/// A pure document with one operation, parsed, checked, and then relabelled as a hardware
/// file by hand: the AST edit the gate has to survive in the helpers that cannot return an
/// error.
fn relabelled<R>(
    f: impl FnOnce(
        &WarrantFile<'_>,
        &WarrantFile<'_>,
        &coding_adventures_warrant_grammar::checker::CheckedWarrantModule,
    ) -> R,
) -> R {
    let src = "warrant m v1\n  record P(a: U8, b: U8)\n  op h(x: U8) -> (U8, P)\n  labels h:\n    x public\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let pure = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let checked = check_warrant(&pure).expect("checks");
    let mut hw = pure.clone();
    hw.profile = Profile::Hardware;
    f(&pure, &hw, &checked)
}

#[test]
fn the_infallible_helpers_fail_closed_for_a_hardware_file() {
    use coding_adventures_warrant_grammar::corpus::inout_descriptor;
    use coding_adventures_warrant_grammar::evidence::{
        tuple1_field_flip_last_eligible, type_mentions,
    };
    relabelled(|pure, hw, checked| {
        let Some(Declaration::Op(op)) = pure
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Op(_)))
        else {
            panic!("op")
        };
        // The pure answers, to show the helpers do something.
        assert!(tuple1_field_flip_last_eligible(pure, op));
        assert!(type_mentions(pure, &op.return_type, "P"));
        assert!(!type_mentions(pure, &op.params[0].param_type, "P"));
        assert!(inout_descriptor(pure, checked, "h").is_none());
        // Hardware: not eligible, always "mentions", no descriptor.
        assert!(!tuple1_field_flip_last_eligible(hw, op));
        assert!(type_mentions(hw, &op.params[0].param_type, "P"));
    });
}

#[test]
fn inout_descriptor_gives_none_for_a_hardware_file_that_would_have_one() {
    use coding_adventures_warrant_grammar::corpus::inout_descriptor;
    let src = "warrant m v1\n  op z(buf: inout Bytes) -> Bytes\n  labels z:\n    buf public\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let pure = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    let checked = check_warrant(&pure).expect("checks");
    assert!(inout_descriptor(&pure, &checked, "z").is_some());
    let mut hw = pure.clone();
    hw.profile = Profile::Hardware;
    assert!(inout_descriptor(&hw, &checked, "z").is_none());
}

#[test]
fn a_hardware_model_is_refused_by_the_realizes_binding_lane() {
    use coding_adventures_warrant_grammar::binding::{
        validate_realizations, ModelModule, Realization,
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../specs/fixtures/warrant-profile-algorithm-v1");
    let ops_src = std::fs::read_to_string(dir.join("bind-ops.warrant")).unwrap();
    let model_src = std::fs::read_to_string(dir.join("bind-model.warrant")).unwrap();
    let mut r = BTreeMap::new();
    r.insert(
        "nand_gate".to_string(),
        Realization {
            module: "logic_gates_model".into(),
            model: "nand_gate".into(),
            embedding: "int-by-value".into(),
            panic_messages: Vec::new(),
        },
    );
    let ops_doc = SourceDocument::admit(ops_src.as_bytes(), SourceLimits::default()).unwrap();
    let ops_layout = capture_layout(&ops_doc, LayoutLimits::default()).unwrap();
    let ops_file = parse_document(&ops_layout, &ops_doc, ParserLimits::default()).unwrap();
    let ops = check_warrant(&ops_file).unwrap();
    let doc = SourceDocument::admit(model_src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut mfile = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    // The control: as an algorithm module it is accepted.
    let mchecked = check_warrant(&mfile).unwrap();
    assert!(validate_realizations(&ops, &r, &[ModelModule::new(&mfile, &mchecked)]).is_ok());
    mfile.profile = Profile::Hardware;
    let m = ModelModule::new(&mfile, &mchecked);
    let e = validate_realizations(&ops, &r, &[m]).expect_err("refused");
    assert_eq!(e.code, CheckDiag::W0809);
    assert_eq!(e.to_string(), text("realizes-binding"));
}

// ---- no evidence from a hardware evaluator (VER04w 10) -------------------------------------

#[test]
fn a_hardware_evaluator_yields_no_example_case() {
    use coding_adventures_warrant_grammar::codegen::extract_example_case;
    with_hardware(LANE_REFUSAL, |file, _| {
        let Some(Declaration::Example(ex)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Example(_)))
        else {
            panic!("example")
        };
        for mut ev in [
            Evaluator::new_hardware(file, CodegenLimits::default()),
            Evaluator::new(file, CodegenLimits::default()),
        ] {
            let e = extract_example_case(ex.name, &ex.body, &mut ev).expect_err("refused");
            expect_codegen(e, "rust-l0");
        }
    });
}

// ---- evaluator ----------------------------------------------------------------------------

#[test]
fn an_evaluator_built_by_new_refuses_every_fallible_call_and_does_nothing_else() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let mut ev = Evaluator::new(file, CodegenLimits::default());
        let ex = file
            .declarations
            .iter()
            .find_map(|d| match d {
                Declaration::Example(e) => Some(e),
                _ => None,
            })
            .unwrap();
        for _ in 0..3 {
            let e = ev.eval(&ex.body, &HashMap::new()).expect_err("refused");
            expect_codegen(e, "rust-eval");
        }
        // The refusal is first: no work, no data, no depth was charged.
        assert_eq!(ev.work_used(), 0);
        assert_eq!(ev.data_used(), 0);
        ev.reset_work();
        assert_eq!(ev.work_used(), 0);
    });
}

// ---- generators ---------------------------------------------------------------------------

const BINDINGS: &str = "package gate\nrevision r1\nspec lane-refusal.warrant\noutput out.rs\n\
                        seed 1\nproperty_cases 1\nfuzz_iterations 1\nnegctl_fuzz_iterations 1\n\
                        op f export=f faults=always_true\n";

fn options() -> EvidenceOptions {
    let b = parse_evidence_bindings(BINDINGS).expect("bindings");
    EvidenceOptions {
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
    }
}

#[test]
fn the_l0_generators_refuse_with_the_l0_lane() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let checked = check_hardware(file).unwrap();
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
    });
}

#[test]
fn the_evidence_generators_and_planner_refuse_with_the_evidence_lane() {
    with_hardware(LANE_REFUSAL, |file, doc| {
        let checked = check_hardware(file).unwrap();
        let bindings = parse_evidence_bindings(BINDINGS).unwrap();
        let opts = options();
        let ctx = EvidenceSourceContext {
            warrant: doc,
            bindings: BINDINGS.as_bytes(),
        };
        expect_codegen(
            compile_rust_evidence_harness(file, &checked, &bindings, &opts).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            compile_rust_evidence_harness_with_tables(
                file,
                &checked,
                &bindings,
                &opts,
                &TableSet::NONE,
            )
            .unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            compile_rust_evidence_harness_with_source_context(
                file,
                &checked,
                &bindings,
                &opts,
                &TableSet::NONE,
                ctx,
            )
            .unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            generate_evidence_harness(file, &bindings.manifest, &opts).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            generate_evidence_harness_with_tables(file, &bindings.manifest, &opts, &TableSet::NONE)
                .unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            plan_evidence_registrations(file, &checked, &bindings, &opts, ctx).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(
            load_document_tables(file, Path::new(".")).unwrap_err(),
            "rust-evidence",
        );
        expect_codegen(classify_claims(file).unwrap_err(), "rust-evidence");
        expect_codegen(extract_claim_cases(file).unwrap_err(), "rust-evidence");
        let e =
            coding_adventures_warrant_grammar::driver::validate_driver_consistency(file, &bindings)
                .unwrap_err();
        assert_eq!(e.code, CheckDiag::W0809);
        assert_eq!(e.to_string(), text("rust-evidence"));
    });
}

#[test]
fn the_v1_corpus_compiler_refuses_with_the_corpus_v1_lane() {
    with_hardware(LANE_REFUSAL, |file, _| {
        let e = generate_corpus(file, LANE_REFUSAL.as_bytes()).unwrap_err();
        assert_eq!(e.to_string(), text("corpus-v1"));
    });
}

// ---- refuse_in_lane -----------------------------------------------------------------------

#[test]
fn refuse_in_lane_names_every_lane_of_the_registry() {
    let ids: Vec<&str> = Lane::ALL.iter().map(|l| l.id()).collect();
    assert_eq!(
        ids,
        [
            "rust-parse",
            "rust-check",
            "rust-eval",
            "rust-l0",
            "rust-evidence",
            "corpus-v1",
            "corpus-v2",
            "realizes-binding",
            "rust-domain"
        ]
    );
    with_hardware(LANE_REFUSAL, |file, _| {
        for lane in Lane::ALL {
            let r: LaneRefusal = refuse_in_lane(file, lane).expect_err("refused");
            assert_eq!(r.lane, lane);
            assert_eq!(r.code(), "W0809");
            assert_eq!(r.to_string(), text(lane.id()));
            assert_eq!(format!("{lane}"), lane.id());
        }
    });
}

#[test]
fn refuse_in_lane_lets_the_other_profiles_through() {
    for src in [
        "warrant m v1\n  model f(a: Bool) -> Bool = a\n",
        "warrant m v1 profile algorithm\n  model f(a: Bool) -> Bool = a\n",
    ] {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        for lane in Lane::ALL {
            assert!(refuse_in_lane(&file, lane).is_ok());
        }
    }
}

// ---- the ordinary entries are unchanged for every other profile ---------------------------

#[test]
fn pure_and_algorithm_documents_still_pass_every_ordinary_entry() {
    for src in [
        "warrant m v1\n  model f(a: Bool) -> Bool = a\n  example e:\n    f(true) == true\n",
        "warrant m v1 profile algorithm\n  model f(a: Bool) -> Bool = a\n  example e:\n    f(true) == true\n",
    ] {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        check_warrant(&file).expect("checks");
        let mut ev = Evaluator::new(&file, CodegenLimits::default());
        let Some(Declaration::Example(ex)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Example(_)))
        else {
            panic!("example")
        };
        assert_eq!(ev.eval(&ex.body, &HashMap::new()).unwrap(), EvalValue::Bool(true));
    }
}
