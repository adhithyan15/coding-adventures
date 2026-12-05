//! Reflection directions are checked against the exact, ordered PIF prefix.

use adl_prelude::ProofLayerError;
use coding_adventures_sha256::sha256_hex;
use lean_kernel::pif::{read, FileClass, GateInputs, Kind, PifError};
use lean_kernel::{Environment, Name};
use pif_check::chain::Loaded;
use pif_check::footprint::Footprinter;
use pif_check::printcheck::check_reviewed_file;
use pif_check::Digest;
use pif_writer::{BinderInfo, Expr, Level, Writer};

const PRELUDE: &[u8] = include_bytes!("../../../../specs/data/pif/prelude.pif");
const ADL_CORE: &[u8] = include_bytes!("../../../../specs/data/pif/adl-core.pif");
const ADL_NAT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-nat.pif");

fn base_files() -> [&'static [u8]; 3] {
    [PRELUDE, ADL_CORE, ADL_NAT]
}

fn base_digests() -> [String; 3] {
    base_files().map(sha256_hex)
}

fn generated_helper() -> String {
    adl_prelude::generate_proof_helpers(&base_files()).unwrap()
}

fn helper_digests() -> [String; 4] {
    let mut digests = base_digests().to_vec();
    digests.push(sha256_hex(generated_helper().as_bytes()));
    digests.try_into().unwrap()
}

fn generated_reflection() -> String {
    let helper = generated_helper();
    let prefix = [PRELUDE, ADL_CORE, ADL_NAT, helper.as_bytes()];
    adl_prelude::generate_nat_beq_reflection_helpers(&prefix).unwrap()
}

fn full_chain_digests() -> [String; 5] {
    let mut digests = helper_digests().to_vec();
    digests.push(sha256_hex(generated_reflection().as_bytes()));
    digests.try_into().unwrap()
}

fn n(dotted: &str) -> Name {
    Name::from_dotted(dotted)
}

fn read_base() -> lean_kernel::pif::ReadReport {
    let base = base_digests();
    let p = read(
        Environment::new(),
        PRELUDE,
        &GateInputs {
            class: FileClass::Reviewed,
            ..GateInputs::default()
        },
    )
    .unwrap();
    let core = read(
        p.env,
        ADL_CORE,
        &GateInputs {
            class: FileClass::Reviewed,
            expected_imports: vec![base[0].clone()],
            ..GateInputs::default()
        },
    )
    .unwrap();
    read(
        core.env,
        ADL_NAT,
        &GateInputs {
            class: FileClass::Reviewed,
            expected_imports: base[..2].to_vec(),
            ..GateInputs::default()
        },
    )
    .unwrap()
}

fn read_prefix() -> lean_kernel::pif::ReadReport {
    let base = read_base();
    read(
        base.env,
        generated_helper().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: base_digests().to_vec(),
            ..GateInputs::default()
        },
    )
    .unwrap()
}

fn read_reflection() -> lean_kernel::pif::ReadReport {
    let prefix = read_prefix();
    read(
        prefix.env,
        generated_reflection().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: helper_digests().to_vec(),
            ..GateInputs::default()
        },
    )
    .unwrap()
}

fn constant(writer: &mut Writer, dotted: &str) -> Expr {
    let name = writer.name(dotted).unwrap();
    writer.constant(name, &[])
}

fn app(writer: &mut Writer, f: Expr, args: &[Expr]) -> Expr {
    writer.app_many(f, args)
}

fn eq(writer: &mut Writer, ty: Expr, left: Expr, right: Expr) -> Expr {
    let level = writer.level_succ(Level::ZERO);
    let eq = writer.name("Eq").unwrap();
    let eq = writer.constant(eq, &[level]);
    app(writer, eq, &[ty, left, right])
}

fn pi(writer: &mut Writer, binder: &str, ty: Expr, body: Expr) -> Expr {
    let name = writer.name(binder).unwrap();
    writer.pi(BinderInfo::Default, name, ty, body)
}

fn lam(writer: &mut Writer, binder: &str, ty: Expr, body: Expr) -> Expr {
    let name = writer.name(binder).unwrap();
    writer.lam(BinderInfo::Default, name, ty, body)
}

#[test]
fn generator_rejects_invalid_or_overlong_base_prefixes() {
    assert_eq!(
        adl_prelude::generate_nat_beq_reflection_helpers(&[]),
        Err(ProofLayerError::MissingBasePrefix)
    );
    assert_eq!(
        adl_prelude::generate_nat_beq_reflection_helpers(&[b"" as &[u8]]),
        Err(ProofLayerError::EmptyPrefixFile { index: 0 })
    );
    let layer = b"base";
    let mut too_many = vec![layer.as_slice(); 65];
    too_many[0] = b"";
    assert_eq!(
        adl_prelude::generate_nat_beq_reflection_helpers(&too_many),
        Err(ProofLayerError::TooManyImports {
            count: 65,
            maximum: 64
        })
    );
}

#[test]
fn helper_then_nat_directions_regenerate_exact_in_memory_bytes() {
    let digests = base_digests();
    assert_eq!(
        digests[0],
        "f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2"
    );
    assert_eq!(
        digests[1],
        "e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd"
    );
    assert_eq!(
        digests[2],
        "f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520"
    );

    let helper = generated_helper();
    assert_eq!(helper.len(), 2312);
    assert_eq!(
        sha256_hex(helper.as_bytes()),
        "4022030e29f8df0396bd40ce74eae5f63ba93cd070feab386df420d7c80a33fb"
    );
    let reflection = generated_reflection();
    assert_eq!(
        sha256_hex(reflection.as_bytes()),
        "a0e2e771b3caec12c2495b3e0d08dd150d8f52a1fb2638e32f459a7dedc4a090"
    );
    let imports = reflection
        .lines()
        .filter(|line| line.starts_with("import "))
        .collect::<Vec<_>>();
    assert_eq!(
        imports,
        helper_digests()
            .iter()
            .map(|digest| format!("import sha256:{digest}"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn proof_side_reader_accepts_exactly_soundness_and_completeness_without_goals_or_axioms() {
    let reflection = generated_reflection();
    let report = read_reflection();
    assert_eq!(
        report.profile,
        ("native".to_owned(), "adl-nat-beq-reflection 0.1".to_owned())
    );
    assert_eq!(
        report
            .decls
            .iter()
            .map(|decl| decl.name.clone())
            .collect::<Vec<_>>(),
        vec![n("AdlProof.Nat.beq_sound"), n("AdlProof.Nat.beq_complete"),]
    );
    assert!(report
        .decls
        .iter()
        .all(|decl| matches!(decl.kind, Kind::Theorem)));
    assert!(report.goals.is_empty());
    check_reviewed_file(reflection.as_bytes(), &report.env, &report.decls)
        .expect("the proof fixture printer round-trips the kernel-accepted declarations");
    assert!(!reflection.lines().any(|line| line.starts_with("axiom ")));
    assert!(!reflection.lines().any(|line| line.starts_with("goal ")));
}

#[test]
fn kernel_checks_both_universal_direction_types_independently() {
    let reflection_report = read_reflection();
    let imports = full_chain_digests();
    let mut writer = Writer::new("native", "adl-nat-reflection-type-check 0.1").unwrap();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let nat = constant(&mut writer, "Nat");
    let bool_type = constant(&mut writer, "Bool");
    let beq = constant(&mut writer, "Adl.Nat.beq");
    let true_value = constant(&mut writer, "Bool.true");
    let a = writer.var(1);
    let b = writer.var(0);
    let compared = app(&mut writer, beq, &[a, b]);
    let beq_true = eq(&mut writer, bool_type, compared, true_value);
    let conclusion_left = writer.var(2);
    let conclusion_right = writer.var(1);
    let endpoints_equal = eq(&mut writer, nat, conclusion_left, conclusion_right);
    let sound_body = pi(&mut writer, "beq_true", beq_true, endpoints_equal);
    let sound_type = pi(&mut writer, "right", nat, sound_body);
    let sound_type = pi(&mut writer, "left", nat, sound_type);
    let sound = constant(&mut writer, "AdlProof.Nat.beq_sound");
    let sound_check_name = writer.name("AdlProof.Check.sound_type").unwrap();
    writer
        .theorem(sound_check_name, &[], sound_type, sound)
        .unwrap();
    let a = writer.var(1);
    let b = writer.var(0);
    let endpoints_equal = eq(&mut writer, nat, a, b);
    let conclusion_left = writer.var(2);
    let conclusion_right = writer.var(1);
    let conclusion_beq = app(&mut writer, beq, &[conclusion_left, conclusion_right]);
    let conclusion_true = eq(&mut writer, bool_type, conclusion_beq, true_value);
    let complete_body = pi(
        &mut writer,
        "eq_left_right",
        endpoints_equal,
        conclusion_true,
    );
    let complete_type = pi(&mut writer, "right", nat, complete_body);
    let complete_type = pi(&mut writer, "left", nat, complete_type);
    let complete = constant(&mut writer, "AdlProof.Nat.beq_complete");
    let complete_check_name = writer.name("AdlProof.Check.complete_type").unwrap();
    writer
        .theorem(complete_check_name, &[], complete_type, complete)
        .unwrap();

    let expected_file = writer.to_text();
    assert!(!expected_file.lines().any(|line| line.starts_with("axiom ")));
    assert!(!expected_file.lines().any(|line| line.starts_with("goal ")));
    let check = read(
        reflection_report.env,
        expected_file.as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: imports.to_vec(),
            ..GateInputs::default()
        },
    );
    let checked = match check {
        Ok(checked) => checked,
        Err(error) => panic!("independent expected statements were refused: {error:?}"),
    };
    assert!(checked.goals.is_empty());
    assert_eq!(
        checked
            .decls
            .iter()
            .map(|decl| decl.name.clone())
            .collect::<Vec<_>>(),
        vec![
            n("AdlProof.Check.sound_type"),
            n("AdlProof.Check.complete_type"),
        ]
    );
    assert!(checked
        .decls
        .iter()
        .all(|decl| matches!(decl.kind, Kind::Theorem)));
}

#[test]
fn soundness_and_completeness_have_empty_transitive_axiom_footprints() {
    let report = read_reflection();
    let loaded = Loaded {
        env: report.env,
        files: Vec::new(),
        base_environment: Digest::env_start(),
        environment: Digest::env_start(),
    };
    let mut footprint = Footprinter::new(&loaded);
    for name in ["AdlProof.Nat.beq_sound", "AdlProof.Nat.beq_complete"] {
        assert!(footprint.of(&n(name)).unwrap().is_empty(), "{name}");
    }
}

#[test]
fn kernel_rejects_a_wrong_mixed_constructor_branch_and_wrong_successor_congruence() {
    let prefix = read_prefix();
    let imports = helper_digests().to_vec();
    let mut writer = Writer::new("native", "adl-nat-reflection-negative-tests 0.1").unwrap();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let nat = constant(&mut writer, "Nat");
    let bool_type = constant(&mut writer, "Bool");
    let beq = constant(&mut writer, "Adl.Nat.beq");
    let zero = constant(&mut writer, "Nat.zero");
    let succ = constant(&mut writer, "Nat.succ");
    let true_value = constant(&mut writer, "Bool.true");
    let refl_level = writer.level_succ(Level::ZERO);
    let refl = writer.name("Eq.refl").unwrap();
    let refl = writer.constant(refl, &[refl_level]);

    // `beq 0 (succ b)` reduces to false, so this forged true branch cannot be reflexive.
    let b = writer.var(0);
    let succ_b = app(&mut writer, succ, &[b]);
    let comparison = app(&mut writer, beq, &[zero, succ_b]);
    let false_branch_type = eq(&mut writer, bool_type, comparison, true_value);
    let false_branch_proof = app(&mut writer, refl, &[bool_type, true_value]);
    let false_branch_proof = lam(&mut writer, "b", nat, false_branch_proof);
    let false_branch_type = pi(&mut writer, "b", nat, false_branch_type);
    let bad_mixed_name = writer.name("AdlProof.bad_mixed_branch").unwrap();
    writer
        .theorem(bad_mixed_name, &[], false_branch_type, false_branch_proof)
        .unwrap();

    let result = read(
        prefix.env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: imports.clone(),
            ..GateInputs::default()
        },
    );
    assert!(matches!(
        result,
        Err(PifError::Kernel(
            lean_kernel::KernelError::TypeMismatch { .. }
        ))
    ));

    // Check the congruence negative on its own, so the earlier malformed
    // mixed branch cannot mask whether this proof is rejected.
    let prefix = read_prefix();
    let mut writer = Writer::new("native", "adl-nat-reflection-bad-congruence 0.1").unwrap();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let nat = constant(&mut writer, "Nat");
    let succ = constant(&mut writer, "Nat.succ");
    let a = writer.var(1);
    let b = writer.var(0);
    let equality_type = eq(&mut writer, nat, a, b);
    let left_var = writer.var(2);
    let left = app(&mut writer, succ, &[left_var]);
    let right_var = writer.var(1);
    let right = app(&mut writer, succ, &[right_var]);
    let result_type = eq(&mut writer, nat, left, right);
    let false_proof = constant(&mut writer, "Nat.zero");
    let proof = lam(&mut writer, "eq_ab", equality_type, false_proof);
    let proof = lam(&mut writer, "b", nat, proof);
    let proof = lam(&mut writer, "a", nat, proof);
    let theorem_type = {
        let premise = pi(&mut writer, "eq_ab", equality_type, result_type);
        let right = pi(&mut writer, "b", nat, premise);
        pi(&mut writer, "a", nat, right)
    };
    let name = writer.name("AdlProof.bad_successor_congr").unwrap();
    writer.theorem(name, &[], theorem_type, proof).unwrap();
    let result = read(
        prefix.env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: imports,
            ..GateInputs::default()
        },
    );
    assert!(matches!(
        result,
        Err(PifError::Kernel(
            lean_kernel::KernelError::TypeMismatch { .. }
        ))
    ));
}

#[test]
fn reader_rejects_missing_or_reordered_base_imports() {
    let reflection = generated_reflection();
    let [prelude, core, nat, helper] = helper_digests();
    for expected_imports in [
        vec![prelude.clone(), core.clone(), nat.clone()],
        vec![prelude, nat, core, helper],
    ] {
        let result = read(
            read_prefix().env,
            reflection.as_bytes(),
            &GateInputs {
                class: FileClass::ProofSide,
                expected_imports,
                ..GateInputs::default()
            },
        );
        let error = match result {
            Ok(_) => panic!("reader accepted a missing or reordered Nat proof import"),
            Err(error) => error,
        };
        assert_eq!(error, PifError::ImportMismatch);
    }
}
