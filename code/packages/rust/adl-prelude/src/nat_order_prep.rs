//! Test-only preparation for the Nat portion of the eventual combined order layer.
//!
//! This module emits only in-memory PIF under a private profile. It has no stable artifact,
//! public generator, CLI mode, or repository-input route.

use super::*;
use lean_kernel::pif::{read, FileClass, GateInputs, Kind, PifError};
use lean_kernel::{Environment, KernelError, Name};
use pif_check::chain::Loaded;
use pif_check::footprint::Footprinter;
use pif_check::printcheck::check_reviewed_file;
use pif_check::Digest;
use pif_writer::Expr;

const B6_FILES: usize = 6;

#[derive(Debug, PartialEq, Eq)]
enum PrefixError {
    WrongLength { count: usize, expected: usize },
    Invalid(LayerInputError),
}

fn prepare(prefix: &[&[u8]]) -> Result<String, PrefixError> {
    if prefix.len() != B6_FILES {
        return Err(PrefixError::WrongLength {
            count: prefix.len(),
            expected: B6_FILES,
        });
    }
    let writer =
        writer_with_prefix(prefix, "adl-order-preparation 0.1").map_err(PrefixError::Invalid)?;
    let mut g = Generator { writer };
    order::write_nat(&mut g);
    Ok(g.writer.to_text())
}

fn name(dotted: &str) -> Name {
    Name::from_dotted(dotted)
}

fn files_b6() -> Vec<Vec<u8>> {
    let b4 = [
        include_bytes!("../../../../specs/data/pif/prelude.pif").as_slice(),
        include_bytes!("../../../../specs/data/pif/adl-core.pif").as_slice(),
        include_bytes!("../../../../specs/data/pif/adl-nat.pif").as_slice(),
        include_bytes!("../../../../specs/data/pif/adl-int.pif").as_slice(),
    ];
    let additive = generate_int_additive(&b4).unwrap();
    assert_eq!(
        additive.as_bytes(),
        include_bytes!("../../../../specs/data/pif/adl-int-additive.pif")
    );
    let mut files: Vec<Vec<u8>> = b4.iter().map(|file| file.to_vec()).collect();
    files.push(additive.into_bytes());
    let prefix: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    let multiplicative = generate_int_multiplicative(&prefix).unwrap();
    assert_eq!(
        multiplicative.as_bytes(),
        include_bytes!("../../../../specs/data/pif/adl-int-multiplicative.pif")
    );
    files.push(multiplicative.into_bytes());
    assert_eq!(
        files
            .iter()
            .map(|file| sha256_hex(file))
            .collect::<Vec<_>>(),
        [
            "f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2",
            "e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd",
            "f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520",
            "683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac",
            "2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee",
            "0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0",
        ]
    );
    files
}

fn load_chain(files: &[Vec<u8>]) -> lean_kernel::pif::ReadReport {
    let digests: Vec<_> = files.iter().map(|file| sha256_hex(file)).collect();
    let mut report = read(Environment::new(), &files[0], &GateInputs::default()).unwrap();
    for (index, file) in files.iter().enumerate().skip(1) {
        report = read(
            report.env,
            file,
            &GateInputs {
                class: FileClass::Reviewed,
                expected_imports: digests[..index].to_vec(),
                ..GateInputs::default()
            },
        )
        .unwrap();
    }
    report
}

fn constant(writer: &mut Writer, dotted: &str) -> Expr {
    let name = writer.name(dotted).unwrap();
    writer.constant(name, &[])
}

fn eq_in(writer: &mut Writer, ty: Expr, left: Expr, right: Expr) -> Expr {
    let level = writer.level_succ(Level::ZERO);
    let eq_name = writer.name("Eq").unwrap();
    let eq = writer.constant(eq_name, &[level]);
    writer.app_many(eq, &[ty, left, right])
}

fn pi(writer: &mut Writer, binder: &str, ty: Expr, body: Expr) -> Expr {
    let name = writer.name(binder).unwrap();
    writer.pi(BinderInfo::Default, name, ty, body)
}

fn signature_probe(writer: &mut Writer, ty: Expr, function: Expr) -> (Expr, Expr) {
    let statement = eq_in(writer, ty, function, function);
    let name = writer.name("Eq.refl").unwrap();
    let level = writer.level_succ(Level::ZERO);
    let refl = writer.constant(name, &[level]);
    let proof = writer.app_many(refl, &[ty, function]);
    (statement, proof)
}

fn expected_probes(writer: &mut Writer) -> Vec<(&'static str, Expr, Expr)> {
    let nat = constant(writer, "Nat");
    let bool_type = constant(writer, "Bool");
    let zero = constant(writer, "Nat.zero");
    let succ = constant(writer, "Nat.succ");
    let yes = constant(writer, "Bool.true");
    let no = constant(writer, "Bool.false");
    let ble = constant(writer, "Adl.Nat.ble");
    let blt = constant(writer, "Adl.Nat.blt");
    let right_arrow = pi(writer, "_", nat, bool_type);
    let carrier = pi(writer, "_", nat, right_arrow);
    let (ble_signature, ble_signature_proof) = signature_probe(writer, carrier, ble);

    let n = writer.var(0);
    let lhs = writer.app_many(ble, &[zero, n]);
    let body = eq_in(writer, bool_type, lhs, yes);
    let ble_zero = pi(writer, "n", nat, body);
    let ble_zero_proof = constant(writer, "Adl.Nat.ble_zero");

    let m = writer.var(0);
    let next_m = writer.app(succ, m);
    let lhs = writer.app_many(ble, &[next_m, zero]);
    let body = eq_in(writer, bool_type, lhs, no);
    let ble_succ_zero = pi(writer, "m", nat, body);
    let ble_succ_zero_proof = constant(writer, "Adl.Nat.ble_succ_zero");

    let m = writer.var(1);
    let n = writer.var(0);
    let next_m = writer.app(succ, m);
    let next_n = writer.app(succ, n);
    let lhs = writer.app_many(ble, &[next_m, next_n]);
    let rhs = writer.app_many(ble, &[m, n]);
    let body = eq_in(writer, bool_type, lhs, rhs);
    let right_arrow = pi(writer, "n", nat, body);
    let ble_succ_succ = pi(writer, "m", nat, right_arrow);
    let ble_succ_succ_proof = constant(writer, "Adl.Nat.ble_succ_succ");

    let (blt_signature, blt_signature_proof) = signature_probe(writer, carrier, blt);
    let m = writer.var(1);
    let n = writer.var(0);
    let lhs = writer.app_many(blt, &[m, n]);
    let next_m = writer.app(succ, m);
    let rhs = writer.app_many(ble, &[next_m, n]);
    let body = eq_in(writer, bool_type, lhs, rhs);
    let right_arrow = pi(writer, "n", nat, body);
    let blt_equation = pi(writer, "m", nat, right_arrow);
    let blt_equation_proof = constant(writer, "Adl.Nat.blt_eq_ble_succ");

    let m = writer.var(0);
    let lhs = writer.app_many(blt, &[m, zero]);
    let body = eq_in(writer, bool_type, lhs, no);
    let blt_zero = pi(writer, "m", nat, body);
    let blt_zero_proof = constant(writer, "Adl.Nat.blt_zero");

    let m = writer.var(1);
    let n = writer.var(0);
    let next_n = writer.app(succ, n);
    let lhs = writer.app_many(blt, &[m, next_n]);
    let rhs = writer.app_many(ble, &[m, n]);
    let body = eq_in(writer, bool_type, lhs, rhs);
    let right_arrow = pi(writer, "n", nat, body);
    let blt_succ = pi(writer, "m", nat, right_arrow);
    let blt_succ_proof = constant(writer, "Adl.Nat.blt_succ");
    vec![
        ("ble_signature", ble_signature, ble_signature_proof),
        ("ble_zero", ble_zero, ble_zero_proof),
        ("ble_succ_zero", ble_succ_zero, ble_succ_zero_proof),
        ("ble_succ_succ", ble_succ_succ, ble_succ_succ_proof),
        ("blt_signature", blt_signature, blt_signature_proof),
        ("blt_eq_ble_succ", blt_equation, blt_equation_proof),
        ("blt_zero", blt_zero, blt_zero_proof),
        ("blt_succ", blt_succ, blt_succ_proof),
    ]
}

fn int_case_probe(
    writer: &mut Writer,
    label: &'static str,
    comparison: Expr,
    left: Expr,
    right: Expr,
    expected: Expr,
) -> (&'static str, Expr, Expr) {
    let nat = constant(writer, "Nat");
    let bool_type = constant(writer, "Bool");
    let lhs = writer.app_many(comparison, &[left, right]);
    let body = eq_in(writer, bool_type, lhs, expected);
    let right_binder = pi(writer, "n", nat, body);
    let statement = pi(writer, "m", nat, right_binder);
    (
        label,
        statement,
        constant(writer, &format!("Adl.Int.{label}")),
    )
}

fn int_order_probes(writer: &mut Writer) -> Vec<(&'static str, Expr, Expr)> {
    let int = constant(writer, "Int");
    let bool_type = constant(writer, "Bool");
    let of_nat = constant(writer, "Int.ofNat");
    let neg_succ = constant(writer, "Int.negSucc");
    let ble = constant(writer, "Adl.Nat.ble");
    let blt = constant(writer, "Adl.Nat.blt");
    let le = constant(writer, "Adl.Int.le");
    let lt = constant(writer, "Adl.Int.lt");
    let yes = constant(writer, "Bool.true");
    let no = constant(writer, "Bool.false");

    let right_arrow = pi(writer, "_", int, bool_type);
    let carrier = pi(writer, "_", int, right_arrow);
    let (le_signature, le_signature_proof) = signature_probe(writer, carrier, le);
    let (lt_signature, lt_signature_proof) = signature_probe(writer, carrier, lt);

    let m = writer.var(1);
    let n = writer.var(0);
    let p_m = writer.app(of_nat, m);
    let p_n = writer.app(of_nat, n);
    let n_m = writer.app(neg_succ, m);
    let n_n = writer.app(neg_succ, n);
    let le_pp = writer.app_many(ble, &[m, n]);
    let le_nn = writer.app_many(ble, &[n, m]);
    let lt_pp = writer.app_many(blt, &[m, n]);
    let lt_nn = writer.app_many(blt, &[n, m]);
    let probes = vec![
        ("le_signature", le_signature, le_signature_proof),
        int_case_probe(writer, "le_ofNat_ofNat", le, p_m, p_n, le_pp),
        int_case_probe(writer, "le_ofNat_negSucc", le, p_m, n_n, no),
        int_case_probe(writer, "le_negSucc_ofNat", le, n_m, p_n, yes),
        int_case_probe(writer, "le_negSucc_negSucc", le, n_m, n_n, le_nn),
        ("lt_signature", lt_signature, lt_signature_proof),
        int_case_probe(writer, "lt_ofNat_ofNat", lt, p_m, p_n, lt_pp),
        int_case_probe(writer, "lt_ofNat_negSucc", lt, p_m, n_n, no),
        int_case_probe(writer, "lt_negSucc_ofNat", lt, n_m, p_n, yes),
        int_case_probe(writer, "lt_negSucc_negSucc", lt, n_m, n_n, lt_nn),
    ];
    probes
}

fn check_imports(files: &[Vec<u8>]) -> Vec<String> {
    files.iter().map(|file| sha256_hex(file)).collect()
}

#[test]
fn private_preparation_loads_after_exact_b6_and_roundtrips() {
    let mut files = files_b6();
    let prefix: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    files.push(prepare(&prefix).unwrap().into_bytes());
    let candidate = files.last().unwrap();
    assert_eq!(
        sha256_hex(candidate),
        "8fb851d9ebb5026dfd8d430109cddc34c7097c737532558710682591238f6f20"
    );
    let report = load_chain(&files);
    assert_eq!(
        report.profile,
        ("native".into(), "adl-order-preparation 0.1".into())
    );
    let expected_names = [
        "Adl.Nat.ble",
        "Adl.Nat.ble_zero",
        "Adl.Nat.ble_succ_zero",
        "Adl.Nat.ble_succ_succ",
        "Adl.Nat.blt",
        "Adl.Nat.blt_eq_ble_succ",
        "Adl.Nat.blt_zero",
        "Adl.Nat.blt_succ",
    ]
    .map(name);
    assert_eq!(
        report
            .decls
            .iter()
            .map(|d| d.name.clone())
            .collect::<Vec<_>>(),
        expected_names
    );
    assert!(report.goals.is_empty());
    for (index, accepted) in report.decls.iter().enumerate() {
        let expected = if index == 0 || index == 4 {
            Kind::Definition
        } else {
            Kind::Theorem
        };
        assert_eq!(accepted.kind, expected);
    }
    check_reviewed_file(candidate, &report.env, &report.decls).unwrap();

    let mut writer = Writer::new("native", "adl-order-private-expected-types 0.1").unwrap();
    let imports = check_imports(&files);
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let probes = expected_probes(&mut writer);
    for (label, ty, proof) in probes {
        let declaration = writer.name(&format!("Checks.NatOrder.{label}")).unwrap();
        writer.theorem(declaration, &[], ty, proof).unwrap();
    }
    let checked = read(
        report.env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: imports,
            ..GateInputs::default()
        },
    )
    .unwrap();
    let expected_probe_names = [
        "Checks.NatOrder.ble_signature",
        "Checks.NatOrder.ble_zero",
        "Checks.NatOrder.ble_succ_zero",
        "Checks.NatOrder.ble_succ_succ",
        "Checks.NatOrder.blt_signature",
        "Checks.NatOrder.blt_eq_ble_succ",
        "Checks.NatOrder.blt_zero",
        "Checks.NatOrder.blt_succ",
    ]
    .map(name);
    assert_eq!(
        checked
            .decls
            .iter()
            .map(|declaration| declaration.name.clone())
            .collect::<Vec<_>>(),
        expected_probe_names
    );
    assert!(checked.goals.is_empty());
    assert!(checked
        .decls
        .iter()
        .all(|declaration| declaration.kind == Kind::Theorem));
    let loaded = Loaded {
        env: checked.env,
        files: vec![],
        base_environment: Digest::env_start(),
        environment: Digest::env_start(),
    };
    let mut footprinter = Footprinter::new(&loaded);
    for declaration in expected_names.into_iter().chain(expected_probe_names) {
        assert!(
            footprinter.of(&declaration).unwrap().is_empty(),
            "{declaration}"
        );
    }
}

#[test]
fn all_eleven_nat_ground_cases_typecheck_in_one_proofside_file() {
    let mut files = files_b6();
    let prefix: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    files.push(prepare(&prefix).unwrap().into_bytes());
    let report = load_chain(&files);
    let imports = check_imports(&files);
    let mut writer = Writer::new("native", "adl-order-private-ground-checks 0.1").unwrap();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let bool_type = constant(&mut writer, "Bool");
    let zero = constant(&mut writer, "Nat.zero");
    let succ = constant(&mut writer, "Nat.succ");
    let one = writer.app(succ, zero);
    let two = writer.app(succ, one);
    let yes = constant(&mut writer, "Bool.true");
    let no = constant(&mut writer, "Bool.false");
    let ble = constant(&mut writer, "Adl.Nat.ble");
    let blt = constant(&mut writer, "Adl.Nat.blt");
    let cases = [
        ("ble_00", writer.app_many(ble, &[zero, zero]), true),
        ("ble_02", writer.app_many(ble, &[zero, two]), true),
        ("ble_10", writer.app_many(ble, &[one, zero]), false),
        ("ble_11", writer.app_many(ble, &[one, one]), true),
        ("ble_12", writer.app_many(ble, &[one, two]), true),
        ("ble_21", writer.app_many(ble, &[two, one]), false),
        ("blt_00", writer.app_many(blt, &[zero, zero]), false),
        ("blt_01", writer.app_many(blt, &[zero, one]), true),
        ("blt_10", writer.app_many(blt, &[one, zero]), false),
        ("blt_12", writer.app_many(blt, &[one, two]), true),
        ("blt_21", writer.app_many(blt, &[two, one]), false),
    ];
    let refl_name = writer.name("Eq.refl").unwrap();
    let refl_level = writer.level_succ(Level::ZERO);
    let refl = writer.constant(refl_name, &[refl_level]);
    for (label, lhs, expected) in cases {
        let rhs = if expected { yes } else { no };
        let ty = eq_in(&mut writer, bool_type, lhs, rhs);
        let proof = writer.app_many(refl, &[bool_type, rhs]);
        let declaration = writer.name(&format!("Checks.NatOrder.{label}")).unwrap();
        writer.theorem(declaration, &[], ty, proof).unwrap();
    }
    let checked = read(
        report.env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: imports,
            ..GateInputs::default()
        },
    )
    .unwrap();
    let expected_names = [
        "Checks.NatOrder.ble_00",
        "Checks.NatOrder.ble_02",
        "Checks.NatOrder.ble_10",
        "Checks.NatOrder.ble_11",
        "Checks.NatOrder.ble_12",
        "Checks.NatOrder.ble_21",
        "Checks.NatOrder.blt_00",
        "Checks.NatOrder.blt_01",
        "Checks.NatOrder.blt_10",
        "Checks.NatOrder.blt_12",
        "Checks.NatOrder.blt_21",
    ]
    .map(name);
    assert_eq!(
        checked
            .decls
            .iter()
            .map(|declaration| declaration.name.clone())
            .collect::<Vec<_>>(),
        expected_names
    );
    assert!(checked.goals.is_empty());
}

#[test]
fn rejects_private_wrong_arity_reordered_imports_and_false_reflexivity() {
    let files = files_b6();
    let prefix: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    for count in [0, 5, 7] {
        let wrong_prefix: Vec<&[u8]> = match count {
            0 => vec![],
            5 => prefix[..5].to_vec(),
            7 => prefix
                .iter()
                .copied()
                .chain([b"extra physical file".as_slice()])
                .collect(),
            _ => unreachable!(),
        };
        assert_eq!(
            prepare(&wrong_prefix),
            Err(PrefixError::WrongLength {
                count,
                expected: B6_FILES
            })
        );
    }
    let candidate = prepare(&prefix).unwrap();
    drop(prefix);

    let mut swapped = files.clone();
    swapped.swap(2, 3);
    let swapped_prefix: Vec<&[u8]> = swapped.iter().map(Vec::as_slice).collect();
    let wrong_order = prepare(&swapped_prefix).unwrap();
    let canonical = load_chain(&files);
    assert!(matches!(
        read(
            canonical.env,
            wrong_order.as_bytes(),
            &GateInputs {
                class: FileClass::Reviewed,
                expected_imports: check_imports(&files),
                ..GateInputs::default()
            }
        ),
        Err(PifError::ImportMismatch)
    ));

    let mut files = files;
    files.push(candidate.into_bytes());
    let report = load_chain(&files);
    let imports = check_imports(&files);
    let mut writer = Writer::new("native", "adl-order-forged-blt 0.1").unwrap();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let nat = constant(&mut writer, "Nat");
    let bool_type = constant(&mut writer, "Bool");
    let yes = constant(&mut writer, "Bool.true");
    let blt = constant(&mut writer, "Adl.Nat.blt");
    let m = writer.var(0);
    let lhs = writer.app_many(blt, &[m, m]);
    let body = eq_in(&mut writer, bool_type, lhs, yes);
    let ty = pi(&mut writer, "m", nat, body);
    let refl_name = writer.name("Eq.refl").unwrap();
    let refl_level = writer.level_succ(Level::ZERO);
    let refl = writer.constant(refl_name, &[refl_level]);
    let inner_proof = writer.app_many(refl, &[bool_type, yes]);
    let binder = writer.name("m").unwrap();
    let proof = writer.lam(BinderInfo::Default, binder, nat, inner_proof);
    let theorem = writer.name("Checks.NatOrder.false_blt_reflexive").unwrap();
    writer.theorem(theorem, &[], ty, proof).unwrap();
    assert!(matches!(
        read(
            report.env,
            writer.to_text().as_bytes(),
            &GateInputs {
                class: FileClass::ProofSide,
                expected_imports: imports,
                ..GateInputs::default()
            }
        ),
        Err(PifError::Kernel(KernelError::TypeMismatch { .. }))
    ));
}

#[test]
fn public_order_candidate_has_exact_kat_inventory_and_reader_roundtrip() {
    let mut files = files_b6();
    let prefix: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    let candidate = generate_order(&prefix).unwrap();
    assert_eq!(candidate.len(), 5239);
    assert_eq!(
        sha256_hex(candidate.as_bytes()),
        "1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180"
    );
    files.push(candidate.into_bytes());
    let report = load_chain(&files);
    assert_eq!(report.profile, ("native".into(), "adl-order 0.1".into()));
    let expected_names = [
        "Adl.Nat.ble",
        "Adl.Nat.ble_zero",
        "Adl.Nat.ble_succ_zero",
        "Adl.Nat.ble_succ_succ",
        "Adl.Nat.blt",
        "Adl.Nat.blt_eq_ble_succ",
        "Adl.Nat.blt_zero",
        "Adl.Nat.blt_succ",
        "Adl.Int.le",
        "Adl.Int.le_ofNat_ofNat",
        "Adl.Int.le_ofNat_negSucc",
        "Adl.Int.le_negSucc_ofNat",
        "Adl.Int.le_negSucc_negSucc",
        "Adl.Int.lt",
        "Adl.Int.lt_ofNat_ofNat",
        "Adl.Int.lt_ofNat_negSucc",
        "Adl.Int.lt_negSucc_ofNat",
        "Adl.Int.lt_negSucc_negSucc",
    ]
    .map(name);
    assert_eq!(
        report
            .decls
            .iter()
            .map(|declaration| declaration.name.clone())
            .collect::<Vec<_>>(),
        expected_names
    );
    assert!(report.goals.is_empty());
    for (index, declaration) in report.decls.iter().enumerate() {
        let is_definition = matches!(index, 0 | 4 | 8 | 13);
        assert_eq!(
            declaration.kind,
            if is_definition {
                Kind::Definition
            } else {
                Kind::Theorem
            }
        );
    }
    check_reviewed_file(files.last().unwrap(), &report.env, &report.decls).unwrap();
}

#[test]
fn all_eighteen_order_types_are_independent_and_axiom_free() {
    let mut files = files_b6();
    let prefix: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    files.push(generate_order(&prefix).unwrap().into_bytes());
    let candidate = files.last().unwrap();
    assert_eq!(
        candidate.len(),
        5239,
        "the public API preserves the reviewed B7 byte count"
    );
    assert_eq!(
        sha256_hex(candidate),
        "1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180"
    );
    let report = load_chain(&files);
    assert_eq!(report.profile, ("native".into(), "adl-order 0.1".into()));
    let expected_candidate_names = [
        "Adl.Nat.ble",
        "Adl.Nat.ble_zero",
        "Adl.Nat.ble_succ_zero",
        "Adl.Nat.ble_succ_succ",
        "Adl.Nat.blt",
        "Adl.Nat.blt_eq_ble_succ",
        "Adl.Nat.blt_zero",
        "Adl.Nat.blt_succ",
        "Adl.Int.le",
        "Adl.Int.le_ofNat_ofNat",
        "Adl.Int.le_ofNat_negSucc",
        "Adl.Int.le_negSucc_ofNat",
        "Adl.Int.le_negSucc_negSucc",
        "Adl.Int.lt",
        "Adl.Int.lt_ofNat_ofNat",
        "Adl.Int.lt_ofNat_negSucc",
        "Adl.Int.lt_negSucc_ofNat",
        "Adl.Int.lt_negSucc_negSucc",
    ]
    .map(name);
    assert_eq!(
        report
            .decls
            .iter()
            .map(|declaration| declaration.name.clone())
            .collect::<Vec<_>>(),
        expected_candidate_names
    );
    assert!(report.goals.is_empty());
    for (index, declaration) in report.decls.iter().enumerate() {
        assert_eq!(
            declaration.kind,
            if matches!(index, 0 | 4 | 8 | 13) {
                Kind::Definition
            } else {
                Kind::Theorem
            }
        );
    }
    check_reviewed_file(candidate, &report.env, &report.decls).unwrap();

    let imports = check_imports(&files);
    let mut writer = Writer::new("native", "adl-order-independent-types 0.1").unwrap();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let mut probes = expected_probes(&mut writer);
    probes.extend(int_order_probes(&mut writer));
    assert_eq!(probes.len(), 18);
    for (label, ty, proof) in &probes {
        let declaration = writer.name(&format!("Checks.Order.{label}")).unwrap();
        writer.theorem(declaration, &[], *ty, *proof).unwrap();
    }
    let checked = read(
        report.env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: imports,
            ..GateInputs::default()
        },
    )
    .unwrap();
    let expected_probe_names = [
        "Checks.Order.ble_signature",
        "Checks.Order.ble_zero",
        "Checks.Order.ble_succ_zero",
        "Checks.Order.ble_succ_succ",
        "Checks.Order.blt_signature",
        "Checks.Order.blt_eq_ble_succ",
        "Checks.Order.blt_zero",
        "Checks.Order.blt_succ",
        "Checks.Order.le_signature",
        "Checks.Order.le_ofNat_ofNat",
        "Checks.Order.le_ofNat_negSucc",
        "Checks.Order.le_negSucc_ofNat",
        "Checks.Order.le_negSucc_negSucc",
        "Checks.Order.lt_signature",
        "Checks.Order.lt_ofNat_ofNat",
        "Checks.Order.lt_ofNat_negSucc",
        "Checks.Order.lt_negSucc_ofNat",
        "Checks.Order.lt_negSucc_negSucc",
    ]
    .map(name);
    assert_eq!(
        checked
            .decls
            .iter()
            .map(|declaration| declaration.name.clone())
            .collect::<Vec<_>>(),
        expected_probe_names
    );
    assert!(checked.goals.is_empty());
    assert!(checked
        .decls
        .iter()
        .all(|declaration| declaration.kind == Kind::Theorem));
    let loaded = Loaded {
        env: checked.env,
        files: Vec::new(),
        base_environment: Digest::env_start(),
        environment: Digest::env_start(),
    };
    let mut footprinter = Footprinter::new(&loaded);
    for declaration in expected_candidate_names
        .into_iter()
        .chain(expected_probe_names)
    {
        assert!(
            footprinter.of(&declaration).unwrap().is_empty(),
            "{declaration}"
        );
    }
}

#[test]
fn all_twenty_seven_nat_and_signed_grounds_check_against_b7() {
    let mut files = files_b6();
    let prefix: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    files.push(generate_order(&prefix).unwrap().into_bytes());
    let report = load_chain(&files);
    let imports = check_imports(&files);
    let mut writer = Writer::new("native", "adl-order-ground-checks 0.1").unwrap();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let bool_type = constant(&mut writer, "Bool");
    let yes = constant(&mut writer, "Bool.true");
    let no = constant(&mut writer, "Bool.false");
    let zero = constant(&mut writer, "Nat.zero");
    let succ = constant(&mut writer, "Nat.succ");
    let one = writer.app(succ, zero);
    let two = writer.app(succ, one);
    let of_nat = constant(&mut writer, "Int.ofNat");
    let neg_succ = constant(&mut writer, "Int.negSucc");
    let p0 = writer.app(of_nat, zero);
    let p1 = writer.app(of_nat, one);
    let p2 = writer.app(of_nat, two);
    let n0 = writer.app(neg_succ, zero);
    let n1 = writer.app(neg_succ, one);
    let n2 = writer.app(neg_succ, two);
    let ble = constant(&mut writer, "Adl.Nat.ble");
    let blt = constant(&mut writer, "Adl.Nat.blt");
    let le = constant(&mut writer, "Adl.Int.le");
    let lt = constant(&mut writer, "Adl.Int.lt");
    let cases = [
        ("nat_ble_00", writer.app_many(ble, &[zero, zero]), true),
        ("nat_ble_02", writer.app_many(ble, &[zero, two]), true),
        ("nat_ble_10", writer.app_many(ble, &[one, zero]), false),
        ("nat_ble_11", writer.app_many(ble, &[one, one]), true),
        ("nat_ble_12", writer.app_many(ble, &[one, two]), true),
        ("nat_ble_21", writer.app_many(ble, &[two, one]), false),
        ("nat_blt_00", writer.app_many(blt, &[zero, zero]), false),
        ("nat_blt_01", writer.app_many(blt, &[zero, one]), true),
        ("nat_blt_10", writer.app_many(blt, &[one, zero]), false),
        ("nat_blt_12", writer.app_many(blt, &[one, two]), true),
        ("nat_blt_21", writer.app_many(blt, &[two, one]), false),
        ("int_le_p0_p0", writer.app_many(le, &[p0, p0]), true),
        ("int_le_p1_p1", writer.app_many(le, &[p1, p1]), true),
        ("int_le_p1_p2", writer.app_many(le, &[p1, p2]), true),
        ("int_le_n0_p1", writer.app_many(le, &[n0, p1]), true),
        ("int_le_n2_n2", writer.app_many(le, &[n2, n2]), true),
        ("int_le_n2_n1", writer.app_many(le, &[n2, n1]), true),
        ("int_le_p2_p1", writer.app_many(le, &[p2, p1]), false),
        ("int_le_p1_n0", writer.app_many(le, &[p1, n0]), false),
        ("int_le_n1_n2", writer.app_many(le, &[n1, n2]), false),
        ("int_lt_p1_p2", writer.app_many(lt, &[p1, p2]), true),
        ("int_lt_n0_p1", writer.app_many(lt, &[n0, p1]), true),
        ("int_lt_n2_n1", writer.app_many(lt, &[n2, n1]), true),
        ("int_lt_p2_p1", writer.app_many(lt, &[p2, p1]), false),
        ("int_lt_p1_n0", writer.app_many(lt, &[p1, n0]), false),
        ("int_lt_n2_n2", writer.app_many(lt, &[n2, n2]), false),
        ("int_lt_n1_n2", writer.app_many(lt, &[n1, n2]), false),
    ];
    let refl_name = writer.name("Eq.refl").unwrap();
    let refl_level = writer.level_succ(Level::ZERO);
    let refl = writer.constant(refl_name, &[refl_level]);
    for (label, lhs, expected) in cases {
        let rhs = if expected { yes } else { no };
        let ty = eq_in(&mut writer, bool_type, lhs, rhs);
        let proof = writer.app_many(refl, &[bool_type, rhs]);
        let declaration = writer.name(&format!("Checks.OrderGround.{label}")).unwrap();
        writer.theorem(declaration, &[], ty, proof).unwrap();
    }
    let checked = read(
        report.env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: imports,
            ..GateInputs::default()
        },
    )
    .unwrap();
    let expected_names = [
        "Checks.OrderGround.nat_ble_00",
        "Checks.OrderGround.nat_ble_02",
        "Checks.OrderGround.nat_ble_10",
        "Checks.OrderGround.nat_ble_11",
        "Checks.OrderGround.nat_ble_12",
        "Checks.OrderGround.nat_ble_21",
        "Checks.OrderGround.nat_blt_00",
        "Checks.OrderGround.nat_blt_01",
        "Checks.OrderGround.nat_blt_10",
        "Checks.OrderGround.nat_blt_12",
        "Checks.OrderGround.nat_blt_21",
        "Checks.OrderGround.int_le_p0_p0",
        "Checks.OrderGround.int_le_p1_p1",
        "Checks.OrderGround.int_le_p1_p2",
        "Checks.OrderGround.int_le_n0_p1",
        "Checks.OrderGround.int_le_n2_n2",
        "Checks.OrderGround.int_le_n2_n1",
        "Checks.OrderGround.int_le_p2_p1",
        "Checks.OrderGround.int_le_p1_n0",
        "Checks.OrderGround.int_le_n1_n2",
        "Checks.OrderGround.int_lt_p1_p2",
        "Checks.OrderGround.int_lt_n0_p1",
        "Checks.OrderGround.int_lt_n2_n1",
        "Checks.OrderGround.int_lt_p2_p1",
        "Checks.OrderGround.int_lt_p1_n0",
        "Checks.OrderGround.int_lt_n2_n2",
        "Checks.OrderGround.int_lt_n1_n2",
    ]
    .map(name);
    assert_eq!(
        checked
            .decls
            .iter()
            .map(|declaration| declaration.name.clone())
            .collect::<Vec<_>>(),
        expected_names
    );
    assert!(checked.goals.is_empty());
    assert!(checked
        .decls
        .iter()
        .all(|declaration| declaration.kind == Kind::Theorem));
}

#[derive(Clone, Copy)]
enum FalseEquation {
    NatBltReflexive,
    IntLePositiveNegative,
    IntLtNegativeReflexive,
}

fn assert_false_equation_is_type_mismatch(files: &[Vec<u8>], case: FalseEquation) {
    let report = load_chain(files);
    let imports = check_imports(files);
    let mut writer = Writer::new("native", "adl-order-forged-equation 0.1").unwrap();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let nat = constant(&mut writer, "Nat");
    let bool_type = constant(&mut writer, "Bool");
    let yes = constant(&mut writer, "Bool.true");
    let refl_name = writer.name("Eq.refl").unwrap();
    let refl_level = writer.level_succ(Level::ZERO);
    let refl = writer.constant(refl_name, &[refl_level]);
    let (name, ty, proof) = match case {
        FalseEquation::NatBltReflexive => {
            let blt = constant(&mut writer, "Adl.Nat.blt");
            let m = writer.var(0);
            let lhs = writer.app_many(blt, &[m, m]);
            let body = eq_in(&mut writer, bool_type, lhs, yes);
            let ty = pi(&mut writer, "m", nat, body);
            let inner = writer.app_many(refl, &[bool_type, yes]);
            let m = writer.name("m").unwrap();
            let proof = writer.lam(BinderInfo::Default, m, nat, inner);
            ("blt_self_true", ty, proof)
        }
        FalseEquation::IntLePositiveNegative => {
            let of_nat = constant(&mut writer, "Int.ofNat");
            let neg_succ = constant(&mut writer, "Int.negSucc");
            let le = constant(&mut writer, "Adl.Int.le");
            let m = writer.var(1);
            let n = writer.var(0);
            let positive = writer.app(of_nat, m);
            let negative = writer.app(neg_succ, n);
            let lhs = writer.app_many(le, &[positive, negative]);
            let body = eq_in(&mut writer, bool_type, lhs, yes);
            let with_n = pi(&mut writer, "n", nat, body);
            let ty = pi(&mut writer, "m", nat, with_n);
            let inner = writer.app_many(refl, &[bool_type, yes]);
            let n_binder = writer.name("n").unwrap();
            let proof = writer.lam(BinderInfo::Default, n_binder, nat, inner);
            let m_binder = writer.name("m").unwrap();
            let proof = writer.lam(BinderInfo::Default, m_binder, nat, proof);
            ("le_positive_negative_true", ty, proof)
        }
        FalseEquation::IntLtNegativeReflexive => {
            let neg_succ = constant(&mut writer, "Int.negSucc");
            let lt = constant(&mut writer, "Adl.Int.lt");
            let m = writer.var(0);
            let negative = writer.app(neg_succ, m);
            let lhs = writer.app_many(lt, &[negative, negative]);
            let body = eq_in(&mut writer, bool_type, lhs, yes);
            let ty = pi(&mut writer, "m", nat, body);
            let inner = writer.app_many(refl, &[bool_type, yes]);
            let m_binder = writer.name("m").unwrap();
            let proof = writer.lam(BinderInfo::Default, m_binder, nat, inner);
            ("lt_negative_self_true", ty, proof)
        }
    };
    let declaration = writer.name(&format!("Checks.OrderForgery.{name}")).unwrap();
    writer.theorem(declaration, &[], ty, proof).unwrap();
    assert!(matches!(
        read(
            report.env,
            writer.to_text().as_bytes(),
            &GateInputs {
                class: FileClass::ProofSide,
                expected_imports: imports,
                ..GateInputs::default()
            }
        ),
        Err(PifError::Kernel(KernelError::TypeMismatch { .. }))
    ));
}

#[test]
fn public_order_prefix_preflight_precedes_hashing_and_checks_import_order() {
    assert_eq!(generate_order(&[]), Err(LayerInputError::MissingBasePrefix));

    let mut oversized = vec![b"opaque".as_slice(); MAX_LAYER_IMPORTS + 1];
    oversized[4] = b"";
    assert_eq!(
        generate_order(&oversized),
        Err(LayerInputError::TooManyImports {
            count: 65,
            maximum: MAX_LAYER_IMPORTS
        })
    );

    for count in [5, 7] {
        let nonempty = vec![b"opaque".as_slice(); count];
        assert_eq!(
            generate_order(&nonempty),
            Err(LayerInputError::WrongOrderPrefixLength { count, expected: 6 })
        );
        let mut empty = nonempty;
        empty[2] = b"";
        assert_eq!(
            generate_order(&empty),
            Err(LayerInputError::EmptyPrefixFile { index: 2 })
        );
    }
    for empty_index in 0..6 {
        let mut prefix = vec![b"opaque".as_slice(); 6];
        prefix[empty_index] = b"";
        assert_eq!(
            generate_order(&prefix),
            Err(LayerInputError::EmptyPrefixFile { index: empty_index })
        );
    }

    let opaque = [
        b"opaque B6 member 0".as_slice(),
        b"opaque B6 member 1".as_slice(),
        b"opaque B6 member 2".as_slice(),
        b"opaque B6 member 3".as_slice(),
        b"opaque B6 member 4".as_slice(),
        b"opaque B6 member 5".as_slice(),
    ];
    let candidate = generate_order(&opaque).unwrap();
    assert_eq!(candidate, generate_order(&opaque).unwrap());
    let imports: Vec<_> = candidate
        .lines()
        .filter_map(|line| line.strip_prefix("import sha256:"))
        .map(str::to_owned)
        .collect();
    assert_eq!(
        imports,
        opaque.map(sha256_hex),
        "opaque buffers test ordered hashing only, not B6 membership"
    );

    let files = files_b6();
    let canonical = load_chain(&files);
    let mut reordered = files.clone();
    reordered.swap(2, 3);
    let reordered_refs: Vec<_> = reordered.iter().map(Vec::as_slice).collect();
    let wrong_order = generate_order(&reordered_refs).unwrap();
    assert!(matches!(
        read(
            canonical.env,
            wrong_order.as_bytes(),
            &GateInputs {
                class: FileClass::Reviewed,
                expected_imports: check_imports(&files),
                ..GateInputs::default()
            }
        ),
        Err(PifError::ImportMismatch)
    ));
}

#[test]
fn kernel_refuses_all_three_forged_order_equations_as_type_mismatch() {
    let mut files = files_b6();
    let prefix: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    files.push(generate_order(&prefix).unwrap().into_bytes());
    for case in [
        FalseEquation::NatBltReflexive,
        FalseEquation::IntLePositiveNegative,
        FalseEquation::IntLtNegativeReflexive,
    ] {
        assert_false_equation_is_type_mismatch(&files, case);
    }
}
