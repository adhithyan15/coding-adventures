//! Proof-side preparation is checked against one exact, ordered signed base.

use coding_adventures_sha256::sha256_hex;
use lean_kernel::pif::{read, FileClass, GateInputs, Kind, PifError};
use lean_kernel::{Environment, Name};
use pif_check::chain::Loaded;
use pif_check::footprint::Footprinter;
use pif_check::Digest;
use pif_writer::{BinderInfo, Level, Writer};

const PRELUDE: &[u8] = include_bytes!("../../../../specs/data/pif/prelude.pif");
const ADL_CORE: &[u8] = include_bytes!("../../../../specs/data/pif/adl-core.pif");
const ADL_NAT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-nat.pif");

fn base_files() -> [&'static [u8]; 3] {
    [PRELUDE, ADL_CORE, ADL_NAT]
}

fn generated_helpers() -> String {
    adl_prelude::generate_proof_helpers(&base_files()).unwrap()
}

fn n(dotted: &str) -> Name {
    Name::from_dotted(dotted)
}

fn base_digests() -> [String; 3] {
    [
        sha256_hex(PRELUDE),
        sha256_hex(ADL_CORE),
        sha256_hex(ADL_NAT),
    ]
}

fn read_base() -> lean_kernel::pif::ReadReport {
    let prelude = read(
        Environment::new(),
        PRELUDE,
        &GateInputs {
            class: FileClass::Reviewed,
            ..GateInputs::default()
        },
    )
    .unwrap();
    let digests = base_digests();
    let core = read(
        prelude.env,
        ADL_CORE,
        &GateInputs {
            class: FileClass::Reviewed,
            expected_imports: vec![digests[0].clone()],
            ..GateInputs::default()
        },
    )
    .unwrap();
    read(
        core.env,
        ADL_NAT,
        &GateInputs {
            class: FileClass::Reviewed,
            expected_imports: digests[..2].to_vec(),
            ..GateInputs::default()
        },
    )
    .unwrap()
}

fn read_helpers() -> lean_kernel::pif::ReadReport {
    let base = read_base();
    let generated = generated_helpers();
    read(
        base.env,
        generated.as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: base_digests().to_vec(),
            ..GateInputs::default()
        },
    )
    .unwrap()
}

#[test]
fn proof_helper_api_emits_the_exact_reviewed_immutable_base_bytes() {
    let generated = generated_helpers();
    assert_eq!(
        sha256_hex(generated.as_bytes()),
        "4022030e29f8df0396bd40ce74eae5f63ba93cd070feab386df420d7c80a33fb"
    );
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
    assert_eq!(
        generated.as_str(),
        adl_prelude::generate_proof_helpers(&base_files()).unwrap()
    );
    let imports: Vec<_> = generated
        .lines()
        .filter(|line| line.starts_with("import "))
        .collect();
    assert_eq!(
        imports,
        digests
            .iter()
            .map(|digest| format!("import sha256:{digest}"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn proof_side_reader_accepts_only_the_three_theorem_helpers_without_goals_or_axioms() {
    let generated = generated_helpers();
    let report = read_helpers();
    assert!(report.goals.is_empty());
    assert_eq!(
        report
            .decls
            .iter()
            .map(|decl| decl.name.clone())
            .collect::<Vec<_>>(),
        vec![
            n("AdlProof.false_ne_true"),
            n("AdlProof.succ_congr"),
            n("AdlProof.nat_beq_self"),
        ]
    );
    assert!(report
        .decls
        .iter()
        .all(|decl| matches!(decl.kind, Kind::Theorem)));
    assert!(report.env.contains(&n("AdlProof.false_ne_true")));
    assert!(report.env.contains(&n("AdlProof.succ_congr")));
    assert!(report.env.contains(&n("AdlProof.nat_beq_self")));
    assert!(!generated.lines().any(|line| line.starts_with("axiom ")));
    assert!(!generated.lines().any(|line| line.starts_with("goal ")));
}

#[test]
fn helper_types_match_independently_built_expected_statements() {
    let generated = generated_helpers();
    let helper_report = read_helpers();
    let digests = base_digests();
    let proof_digest = sha256_hex(generated.as_bytes());
    let mut writer = Writer::new("native", "adl-proof-helper-type-checks 0.1")
        .unwrap()
        .ascii_names_only();
    for digest in digests.iter().chain(std::iter::once(&proof_digest)) {
        writer.import(digest).unwrap();
    }

    let bool_type = constant(&mut writer, "Bool", &[]);
    let nat = constant(&mut writer, "Nat", &[]);
    let false_value = constant(&mut writer, "Bool.false", &[]);
    let true_value = constant(&mut writer, "Bool.true", &[]);
    let false_type = constant(&mut writer, "False", &[]);
    let eq_false_true = equality(&mut writer, bool_type, false_value, true_value);
    let false_ne_true_type = {
        let h = writer.name("false_eq_true").unwrap();
        writer.pi(BinderInfo::Default, h, eq_false_true, false_type)
    };
    let false_ne_true = constant(&mut writer, "AdlProof.false_ne_true", &[]);
    let check = writer.name("AdlProof.check_false_ne_true_type").unwrap();
    writer
        .theorem(check, &[], false_ne_true_type, false_ne_true)
        .unwrap();

    let succ = constant(&mut writer, "Nat.succ", &[]);
    let succ_congr_type = {
        let left = writer.var(1);
        let right = writer.var(0);
        let eq_ab = equality(&mut writer, nat, left, right);
        let left = writer.var(2);
        let right = writer.var(1);
        let succ_left = writer.app(succ, left);
        let succ_right = writer.app(succ, right);
        let goal = equality(&mut writer, nat, succ_left, succ_right);
        let h = writer.name("eq_left_right").unwrap();
        let after_h = writer.pi(BinderInfo::Default, h, eq_ab, goal);
        let right = writer.name("right").unwrap();
        let after_right = writer.pi(BinderInfo::Default, right, nat, after_h);
        let left = writer.name("left").unwrap();
        writer.pi(BinderInfo::Default, left, nat, after_right)
    };
    let succ_congr = constant(&mut writer, "AdlProof.succ_congr", &[]);
    let check = writer.name("AdlProof.check_succ_congr_type").unwrap();
    writer
        .theorem(check, &[], succ_congr_type, succ_congr)
        .unwrap();

    let beq = constant(&mut writer, "Adl.Nat.beq", &[]);
    let self_type = {
        let value = writer.var(0);
        let compared = writer.app_many(beq, &[value, value]);
        let statement = equality(&mut writer, bool_type, compared, true_value);
        let n = writer.name("n").unwrap();
        writer.pi(BinderInfo::Default, n, nat, statement)
    };
    let nat_beq_self = constant(&mut writer, "AdlProof.nat_beq_self", &[]);
    let check = writer.name("AdlProof.check_nat_beq_self_type").unwrap();
    writer.theorem(check, &[], self_type, nat_beq_self).unwrap();

    let expected_file = writer.to_text();
    assert!(!expected_file.lines().any(|line| line.starts_with("axiom ")));
    assert!(!expected_file.lines().any(|line| line.starts_with("goal ")));
    let checked = read(
        helper_report.env,
        expected_file.as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: digests
                .into_iter()
                .chain(std::iter::once(proof_digest))
                .collect(),
            ..GateInputs::default()
        },
    )
    .expect("each helper has exactly its independently constructed statement");
    assert!(checked.goals.is_empty());
    assert_eq!(
        checked
            .decls
            .iter()
            .map(|decl| decl.name.clone())
            .collect::<Vec<_>>(),
        vec![
            n("AdlProof.check_false_ne_true_type"),
            n("AdlProof.check_succ_congr_type"),
            n("AdlProof.check_nat_beq_self_type"),
        ]
    );
    assert!(checked
        .decls
        .iter()
        .all(|decl| matches!(decl.kind, Kind::Theorem)));
}

#[test]
fn all_three_helpers_have_empty_transitive_axiom_footprints() {
    let report = read_helpers();
    let loaded = Loaded {
        env: report.env,
        files: Vec::new(),
        base_environment: Digest::env_start(),
        environment: Digest::env_start(),
    };
    let mut footprint = Footprinter::new(&loaded);
    for name in [
        "AdlProof.false_ne_true",
        "AdlProof.succ_congr",
        "AdlProof.nat_beq_self",
    ] {
        assert!(footprint.of(&n(name)).unwrap().is_empty(), "{name}");
    }
}

#[test]
fn reader_rejects_missing_or_reordered_base_imports() {
    let generated = generated_helpers();
    let base = read_base();
    let [prelude, core, nat] = base_digests();
    for expected_imports in [
        vec![prelude.clone(), core.clone()],
        vec![prelude, nat, core],
    ] {
        let result = read(
            read_base().env,
            generated.as_bytes(),
            &GateInputs {
                class: FileClass::ProofSide,
                expected_imports,
                ..GateInputs::default()
            },
        );
        let error = match result {
            Ok(_) => panic!("proofside reader accepted an incomplete or reordered prefix"),
            Err(error) => error,
        };
        assert_eq!(error, PifError::ImportMismatch);
    }
    assert!(base.goals.is_empty());
}

#[test]
fn reader_rejects_a_well_formed_file_with_a_malformed_proof() {
    let digests = base_digests();
    let mut writer = Writer::new("native", "adl-proof-helper-negative 0.1").unwrap();
    for digest in &digests {
        writer.import(digest).unwrap();
    }
    let false_type = constant(&mut writer, "False", &[]);
    let true_value = constant(&mut writer, "Bool.true", &[]);
    let name = writer.name("AdlProof.bad_false_proof").unwrap();
    writer.theorem(name, &[], false_type, true_value).unwrap();
    let result = read(
        read_base().env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: digests.to_vec(),
            ..GateInputs::default()
        },
    );
    let error = match result {
        Ok(_) => panic!("proofside reader accepted a malformed theorem proof"),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        PifError::Kernel(lean_kernel::KernelError::TypeMismatch { .. })
    ));
}

#[test]
fn generator_refuses_missing_empty_and_over_limit_prefixes_without_panicking() {
    use adl_prelude::ProofLayerError::{EmptyPrefixFile, MissingBasePrefix, TooManyImports};
    use adl_prelude::MAX_PROOF_IMPORTS;

    assert_eq!(
        adl_prelude::generate_proof_helpers(&[]),
        Err(MissingBasePrefix)
    );
    assert_eq!(
        adl_prelude::generate_proof_helpers(&[b"base", b""]),
        Err(EmptyPrefixFile { index: 1 })
    );
    let files: Vec<Vec<u8>> = (0..MAX_PROOF_IMPORTS).map(|i| vec![i as u8, 1]).collect();
    let refs: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    let output = adl_prelude::generate_proof_helpers(&refs).unwrap();
    assert_eq!(
        output
            .lines()
            .filter(|line| line.starts_with("import "))
            .count(),
        64
    );
    let mut files: Vec<Vec<u8>> = (0..=MAX_PROOF_IMPORTS).map(|i| vec![i as u8, 1]).collect();
    files[0].clear();
    let refs: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    assert_eq!(
        adl_prelude::generate_proof_helpers(&refs),
        Err(TooManyImports {
            count: 65,
            maximum: 64
        })
    );
}

fn constant(writer: &mut Writer, dotted: &str, levels: &[Level]) -> pif_writer::Expr {
    let name = writer.name(dotted).unwrap();
    writer.constant(name, levels)
}

fn equality(
    writer: &mut Writer,
    ty: pif_writer::Expr,
    left: pif_writer::Expr,
    right: pif_writer::Expr,
) -> pif_writer::Expr {
    let level = writer.level_succ(Level::ZERO);
    let eq = constant(writer, "Eq", &[level]);
    writer.app_many(eq, &[ty, left, right])
}
