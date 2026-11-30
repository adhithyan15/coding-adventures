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
