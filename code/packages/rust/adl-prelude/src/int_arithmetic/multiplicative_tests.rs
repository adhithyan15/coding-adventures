use super::*;
use lean_kernel::pif::{read, FileClass, GateInputs, PifError};
use lean_kernel::{DeclKind, KernelError, Name};
use pif_check::chain::{load_chain, LoadOptions};
use pif_check::control::{ChainEntry, Role};
use pif_check::footprint::footprint;
use pif_check::printcheck::check_reviewed_file;
use pif_check::resolver::{MemSource, Resolver};

const PRELUDE: &[u8] = include_bytes!("../../../../../specs/data/pif/prelude.pif");
const ADL_CORE: &[u8] = include_bytes!("../../../../../specs/data/pif/adl-core.pif");
const ADL_NAT: &[u8] = include_bytes!("../../../../../specs/data/pif/adl-nat.pif");
const ADL_INT: &[u8] = include_bytes!("../../../../../specs/data/pif/adl-int.pif");
const ADL_ADDITIVE: &[u8] = include_bytes!("../../../../../specs/data/pif/adl-int-additive.pif");
const EXPECTED_SHA256: &str = "0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0";

fn base() -> [&'static [u8]; 5] {
    [PRELUDE, ADL_CORE, ADL_NAT, ADL_INT, ADL_ADDITIVE]
}

fn base_digests() -> Vec<String> {
    base().iter().map(|file| sha256_hex(file)).collect()
}

fn candidate() -> String {
    generate_int_multiplicative(&base()).expect("the exact B5 prefix is accepted")
}

fn name(dotted: &str) -> Name {
    Name::from_dotted(dotted)
}

fn load_candidate(bytes: &[u8]) -> pif_check::chain::Loaded {
    let mut source = MemSource::default();
    for member in base().into_iter().chain(std::iter::once(bytes)) {
        source.add(member);
    }
    let entries = [
        ChainEntry {
            role: Role::Prelude,
            digest: pif_check::Digest::of(PRELUDE),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(ADL_CORE),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(ADL_NAT),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(ADL_INT),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(ADL_ADDITIVE),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(bytes),
        },
    ];
    load_chain(&Resolver::new(&source), &entries, &LoadOptions::default())
        .expect("the ordinary reader and kernel accept the complete B6 candidate")
}

fn load_base() -> pif_check::chain::Loaded {
    let mut source = MemSource::default();
    for member in base() {
        source.add(member);
    }
    let entries = [
        ChainEntry {
            role: Role::Prelude,
            digest: pif_check::Digest::of(PRELUDE),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(ADL_CORE),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(ADL_NAT),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(ADL_INT),
        },
        ChainEntry {
            role: Role::Adl,
            digest: pif_check::Digest::of(ADL_ADDITIVE),
        },
    ];
    load_chain(&Resolver::new(&source), &entries, &LoadOptions::default())
        .expect("the actual five-file B5 prefix loads in order")
}

fn constant(writer: &mut Writer, dotted: &str) -> Expr {
    let name = writer.name(dotted).unwrap();
    writer.constant(name, &[])
}

fn pi(writer: &mut Writer, binder: &str, ty: Expr, body: Expr) -> Expr {
    let name = writer.name(binder).unwrap();
    writer.pi(BinderInfo::Default, name, ty, body)
}

fn lam(writer: &mut Writer, binder: &str, ty: Expr, body: Expr) -> Expr {
    let name = writer.name(binder).unwrap();
    writer.lam(BinderInfo::Default, name, ty, body)
}

fn eq(writer: &mut Writer, carrier: Expr, left: Expr, right: Expr) -> Expr {
    let level = writer.level_succ(Level::ZERO);
    let eq = writer.name("Eq").unwrap();
    let eq = writer.constant(eq, &[level]);
    writer.app_many(eq, &[carrier, left, right])
}

fn successor(writer: &mut Writer, value: Expr) -> Expr {
    let succ = constant(writer, "Nat.succ");
    writer.app(succ, value)
}

fn expected_types(writer: &mut Writer) -> Vec<(&'static str, Expr)> {
    let nat = constant(writer, "Nat");
    let int = constant(writer, "Int");
    let zero = constant(writer, "Nat.zero");
    let succ = constant(writer, "Nat.succ");
    let of_nat = constant(writer, "Int.ofNat");
    let neg_succ = constant(writer, "Int.negSucc");
    let nat_mul = constant(writer, "Adl.Nat.mul");
    let int_mul = constant(writer, "Adl.Int.mul");
    let nat_type = pi(writer, "right", nat, nat);
    let int_type = pi(writer, "right", int, int);
    let mut expected = vec![
        ("Adl.Nat.mul", pi(writer, "left", nat, nat_type)),
        ("Adl.Int.mul", pi(writer, "left", int, int_type)),
    ];

    let m = writer.var(0);
    let lhs = writer.app_many(nat_mul, &[m, zero]);
    let body = eq(writer, nat, lhs, zero);
    expected.push(("Adl.Nat.mul_zero", pi(writer, "m", nat, body)));

    let m = writer.var(1);
    let n = writer.var(0);
    let sn = writer.app(succ, n);
    let lhs = writer.app_many(nat_mul, &[m, sn]);
    let previous = writer.app_many(nat_mul, &[m, n]);
    let add = constant(writer, "Pif.Nat.add");
    let rhs = writer.app_many(add, &[previous, m]);
    let equation = eq(writer, nat, lhs, rhs);
    let body = pi(writer, "n", nat, equation);
    expected.push(("Adl.Nat.mul_succ", pi(writer, "m", nat, body)));

    let m = writer.var(1);
    let n = writer.var(0);
    let pm = writer.app(of_nat, m);
    let pn = writer.app(of_nat, n);
    let lhs = writer.app_many(int_mul, &[pm, pn]);
    let nat_product = writer.app_many(nat_mul, &[m, n]);
    let rhs = writer.app(of_nat, nat_product);
    let equation = eq(writer, int, lhs, rhs);
    let body = pi(writer, "n", nat, equation);
    expected.push(("Adl.Int.mul_ofNat_ofNat", pi(writer, "m", nat, body)));

    let m = writer.var(1);
    let n = writer.var(0);
    let left = writer.app(of_nat, m);
    let right = writer.app(neg_succ, n);
    let lhs = writer.app_many(int_mul, &[left, right]);
    let next_n = writer.app(succ, n);
    let product = writer.app_many(nat_mul, &[m, next_n]);
    let magnitude = writer.app(of_nat, product);
    let neg = constant(writer, "Adl.Int.neg");
    let rhs = writer.app(neg, magnitude);
    let equation = eq(writer, int, lhs, rhs);
    let body = pi(writer, "n", nat, equation);
    expected.push(("Adl.Int.mul_ofNat_negSucc", pi(writer, "m", nat, body)));

    let m = writer.var(1);
    let n = writer.var(0);
    let left = writer.app(neg_succ, m);
    let right = writer.app(of_nat, n);
    let lhs = writer.app_many(int_mul, &[left, right]);
    let next_m = writer.app(succ, m);
    let product = writer.app_many(nat_mul, &[next_m, n]);
    let magnitude = writer.app(of_nat, product);
    let rhs = writer.app(neg, magnitude);
    let equation = eq(writer, int, lhs, rhs);
    let body = pi(writer, "n", nat, equation);
    expected.push(("Adl.Int.mul_negSucc_ofNat", pi(writer, "m", nat, body)));

    let m = writer.var(1);
    let n = writer.var(0);
    let left = writer.app(neg_succ, m);
    let right = writer.app(neg_succ, n);
    let lhs = writer.app_many(int_mul, &[left, right]);
    let next_m = writer.app(succ, m);
    let next_n = writer.app(succ, n);
    let product = writer.app_many(nat_mul, &[next_m, next_n]);
    let rhs = writer.app(of_nat, product);
    let equation = eq(writer, int, lhs, rhs);
    let body = pi(writer, "n", nat, equation);
    expected.push(("Adl.Int.mul_negSucc_negSucc", pi(writer, "m", nat, body)));
    expected
}

fn proof_side_with_expected_types(candidate: &[u8]) -> String {
    let mut writer = Writer::new("native", "adl-int-multiplicative-expected-types 0.1")
        .unwrap()
        .ascii_names_only();
    let candidate_digest = sha256_hex(candidate);
    for digest in base_digests()
        .iter()
        .chain(std::iter::once(&candidate_digest))
    {
        writer.import(digest).unwrap();
    }
    let expected = expected_types(&mut writer);
    assert_eq!(
        expected.len(),
        8,
        "all eight public declarations have independent types"
    );
    let mut names: Vec<_> = expected.iter().map(|(source, _)| *source).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(
        names.len(),
        8,
        "the independent probes have distinct full names"
    );
    for (source, ty) in expected {
        let actual = constant(&mut writer, source);
        let check_name = match source {
            "Adl.Nat.mul" => "Checks.Nat.mul_function_type",
            "Adl.Int.mul" => "Checks.Int.mul_function_type",
            "Adl.Nat.mul_zero" => "Checks.Nat.mul_zero",
            "Adl.Nat.mul_succ" => "Checks.Nat.mul_succ",
            "Adl.Int.mul_ofNat_ofNat" => "Checks.Int.mul_ofNat_ofNat",
            "Adl.Int.mul_ofNat_negSucc" => "Checks.Int.mul_ofNat_negSucc",
            "Adl.Int.mul_negSucc_ofNat" => "Checks.Int.mul_negSucc_ofNat",
            "Adl.Int.mul_negSucc_negSucc" => "Checks.Int.mul_negSucc_negSucc",
            _ => unreachable!("expected declaration inventory is closed"),
        };
        let check = writer.name(check_name).unwrap();
        let (statement, proof) = match source {
            "Adl.Nat.mul" | "Adl.Int.mul" => {
                let statement = eq(&mut writer, ty, actual, actual);
                let refl_level = writer.level_succ(Level::ZERO);
                let refl = writer.name("Eq.refl").unwrap();
                let refl = writer.constant(refl, &[refl_level]);
                let proof = writer.app_many(refl, &[ty, actual]);
                (statement, proof)
            }
            _ => (ty, actual),
        };
        writer.theorem(check, &[], statement, proof).unwrap();
    }
    writer.to_text()
}

fn read_probe(candidate: &[u8], probe: &[u8]) -> Result<lean_kernel::pif::ReadReport, PifError> {
    let loaded = load_candidate(candidate);
    let expected_imports = base_digests()
        .into_iter()
        .chain(std::iter::once(sha256_hex(candidate)))
        .collect();
    read(
        loaded.env,
        probe,
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports,
            ..GateInputs::default()
        },
    )
}

#[test]
fn complete_candidate_has_exact_b5_imports_inventory_kinds_printer_and_footprints() {
    let generated = candidate();
    assert_eq!(generated, candidate(), "generation is deterministic");
    assert_eq!(sha256_hex(generated.as_bytes()), EXPECTED_SHA256);
    assert_eq!(generated.lines().count(), 175);
    assert_eq!(generated.len(), 3487);
    let imports: Vec<_> = generated
        .lines()
        .filter(|line| line.starts_with("import "))
        .collect();
    assert_eq!(
        imports,
        base_digests()
            .iter()
            .map(|d| format!("import sha256:{d}"))
            .collect::<Vec<_>>()
    );

    let loaded = load_candidate(generated.as_bytes());
    let candidate_file = loaded.files.last().unwrap();
    let expected = [
        "Adl.Nat.mul",
        "Adl.Nat.mul_zero",
        "Adl.Nat.mul_succ",
        "Adl.Int.mul",
        "Adl.Int.mul_ofNat_ofNat",
        "Adl.Int.mul_ofNat_negSucc",
        "Adl.Int.mul_negSucc_ofNat",
        "Adl.Int.mul_negSucc_negSucc",
    ];
    let names: Vec<_> = candidate_file
        .decls
        .iter()
        .map(|d| d.name.to_string())
        .collect();
    assert_eq!(names, expected.map(str::to_owned));
    assert!(candidate_file.goals.is_empty());
    for (declaration, expected_name) in candidate_file.decls.iter().zip(expected) {
        assert_eq!(declaration.name.to_string(), expected_name);
        let actual = &loaded.env.get(&name(expected_name)).unwrap().kind;
        if expected_name.ends_with(".mul") {
            assert!(matches!(actual, DeclKind::Definition { .. }));
        } else {
            assert!(matches!(actual, DeclKind::Theorem { .. }));
        }
        assert!(footprint(&loaded, &name(expected_name)).unwrap().is_empty());
    }
    check_reviewed_file(generated.as_bytes(), &loaded.env, &candidate_file.decls)
        .expect("candidate passes the reviewed-file printer");
}

#[test]
fn all_six_equations_and_two_signatures_match_independent_types() {
    let generated = candidate();
    let probe = proof_side_with_expected_types(generated.as_bytes());
    let checked = read_probe(generated.as_bytes(), probe.as_bytes())
        .expect("six equations and two signatures match independent types");
    let expected = [
        "Checks.Nat.mul_function_type",
        "Checks.Int.mul_function_type",
        "Checks.Nat.mul_zero",
        "Checks.Nat.mul_succ",
        "Checks.Int.mul_ofNat_ofNat",
        "Checks.Int.mul_ofNat_negSucc",
        "Checks.Int.mul_negSucc_ofNat",
        "Checks.Int.mul_negSucc_negSucc",
    ];
    assert_eq!(checked.decls.len(), expected.len());
    let actual: Vec<_> = checked.decls.iter().map(|d| d.name.clone()).collect();
    assert_eq!(actual, expected.map(Name::from_dotted));
    assert!(checked
        .decls
        .iter()
        .all(|declaration| declaration.kind == lean_kernel::pif::Kind::Theorem));
}

#[test]
fn nat_and_signed_multiplication_ground_cases_reduce_by_reflexivity() {
    let generated = candidate();
    let loaded = load_candidate(generated.as_bytes());
    let mut writer = Writer::new("native", "adl-int-multiplicative-ground 0.1").unwrap();
    let imports = base_digests()
        .into_iter()
        .chain(std::iter::once(sha256_hex(generated.as_bytes())))
        .collect::<Vec<_>>();
    for digest in &imports {
        writer.import(digest).unwrap();
    }
    let nat = constant(&mut writer, "Nat");
    let int = constant(&mut writer, "Int");
    let zero = constant(&mut writer, "Nat.zero");
    let of_nat = constant(&mut writer, "Int.ofNat");
    let neg_succ = constant(&mut writer, "Int.negSucc");
    let mul_nat = constant(&mut writer, "Adl.Nat.mul");
    let mul_int = constant(&mut writer, "Adl.Int.mul");
    let neg = constant(&mut writer, "Adl.Int.neg");
    let one = successor(&mut writer, zero);
    let two = successor(&mut writer, one);
    let three = successor(&mut writer, two);
    let four = successor(&mut writer, three);
    let five = successor(&mut writer, four);
    let six = successor(&mut writer, five);
    let p0 = writer.app(of_nat, zero);
    let p1 = writer.app(of_nat, one);
    let p2 = writer.app(of_nat, two);
    let p3 = writer.app(of_nat, three);
    let p6 = writer.app(of_nat, six);
    let n1 = writer.app(neg_succ, one);
    let n2 = writer.app(neg_succ, two);
    let n5 = writer.app(neg_succ, five);
    let neg_zero = writer.app(neg, p0);
    let int_p1_p0 = writer.app_many(mul_int, &[p1, p0]);
    let int_0_n3 = writer.app_many(mul_int, &[p0, n2]);
    let int_n0_n3 = writer.app_many(mul_int, &[neg_zero, n2]);
    let int_n2_n3 = writer.app_many(mul_int, &[n1, n2]);
    let int_p2_n3 = writer.app_many(mul_int, &[p2, n2]);
    let int_n2_p3 = writer.app_many(mul_int, &[n1, p3]);
    let cases = [
        (
            "nat_one_zero",
            nat,
            writer.app_many(mul_nat, &[one, zero]),
            zero,
        ),
        (
            "nat_zero_three",
            nat,
            writer.app_many(mul_nat, &[zero, three]),
            zero,
        ),
        ("int_one_zero", int, int_p1_p0, p0),
        ("negative_zero_fact", int, neg_zero, p0),
        ("int_zero_negative", int, int_0_n3, p0),
        ("int_negative_zero", int, int_n0_n3, p0),
        ("int_negative_negative", int, int_n2_n3, p6),
        ("int_positive_negative", int, int_p2_n3, n5),
        ("int_negative_positive", int, int_n2_p3, n5),
    ];
    let refl_level = writer.level_succ(Level::ZERO);
    let refl_name = writer.name("Eq.refl").unwrap();
    let refl = writer.constant(refl_name, &[refl_level]);
    for (label, carrier, left, right) in cases {
        let ty = eq(&mut writer, carrier, left, right);
        let proof = writer.app_many(refl, &[carrier, right]);
        let theorem = writer.name(&format!("Checks.{label}")).unwrap();
        writer.theorem(theorem, &[], ty, proof).unwrap();
    }
    read(
        loaded.env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: imports,
            ..GateInputs::default()
        },
    )
    .expect("Nat and all signed multiplication cases reduce by reflexivity");
}

#[test]
fn false_nat_and_int_constructor_equations_are_rejected_as_type_mismatch() {
    let generated = candidate();
    let mut writer = Writer::new("native", "adl-int-multiplicative-forged 0.1").unwrap();
    for digest in base_digests()
        .into_iter()
        .chain(std::iter::once(sha256_hex(generated.as_bytes())))
    {
        writer.import(&digest).unwrap();
    }
    let nat = constant(&mut writer, "Nat");
    let zero = constant(&mut writer, "Nat.zero");
    let one = successor(&mut writer, zero);
    let nat_mul = constant(&mut writer, "Adl.Nat.mul");
    let refl_level = writer.level_succ(Level::ZERO);
    let refl_name = writer.name("Eq.refl").unwrap();
    let refl = writer.constant(refl_name, &[refl_level]);

    let m = writer.var(0);
    let nat_lhs = writer.app_many(nat_mul, &[m, zero]);
    let nat_body = eq(&mut writer, nat, nat_lhs, one);
    let nat_ty = pi(&mut writer, "m", nat, nat_body);
    let nat_proof = writer.app_many(refl, &[nat, one]);
    let nat_proof = lam(&mut writer, "m", nat, nat_proof);
    let nat_name = writer.name("Checks.false_nat_mul_zero").unwrap();
    writer.theorem(nat_name, &[], nat_ty, nat_proof).unwrap();
    let nat_error = match read_probe(generated.as_bytes(), writer.to_text().as_bytes()) {
        Ok(_) => panic!("the false Nat multiplication equation must be rejected"),
        Err(error) => error,
    };
    assert!(matches!(
        nat_error,
        PifError::Kernel(KernelError::TypeMismatch { .. })
    ));

    let mut writer = Writer::new("native", "adl-int-multiplicative-forged-int 0.1").unwrap();
    for digest in base_digests()
        .into_iter()
        .chain(std::iter::once(sha256_hex(generated.as_bytes())))
    {
        writer.import(&digest).unwrap();
    }
    let int = constant(&mut writer, "Int");
    let nat = constant(&mut writer, "Nat");
    let int_mul = constant(&mut writer, "Adl.Int.mul");
    let nat_mul = constant(&mut writer, "Adl.Nat.mul");
    let of_nat = constant(&mut writer, "Int.ofNat");
    let neg_succ = constant(&mut writer, "Int.negSucc");
    let refl_level = writer.level_succ(Level::ZERO);
    let refl_name = writer.name("Eq.refl").unwrap();
    let refl = writer.constant(refl_name, &[refl_level]);
    let m = writer.var(1);
    let n = writer.var(0);
    let positive_m = writer.app(of_nat, m);
    let negative_n = writer.app(neg_succ, n);
    let int_lhs = writer.app_many(int_mul, &[positive_m, negative_n]);
    let next_n = successor(&mut writer, n);
    let product = writer.app_many(nat_mul, &[m, next_n]);
    let int_rhs = writer.app(of_nat, product);
    let int_body = eq(&mut writer, int, int_lhs, int_rhs);
    let int_body = pi(&mut writer, "n", nat, int_body);
    let int_ty = pi(&mut writer, "m", nat, int_body);
    let int_proof = writer.app_many(refl, &[int, int_rhs]);
    let int_proof = lam(&mut writer, "n", nat, int_proof);
    let int_proof = lam(&mut writer, "m", nat, int_proof);
    let int_name = writer.name("Checks.false_int_mixed_mul").unwrap();
    writer.theorem(int_name, &[], int_ty, int_proof).unwrap();
    let int_error = match read_probe(generated.as_bytes(), writer.to_text().as_bytes()) {
        Ok(_) => panic!("the forged constructor equations must be rejected"),
        Err(error) => error,
    };
    assert!(matches!(
        int_error,
        PifError::Kernel(KernelError::TypeMismatch { .. })
    ));
}

#[test]
fn prefix_validation_precedes_hashing_and_preserves_order() {
    assert_eq!(
        generate_int_multiplicative(&[]),
        Err(LayerInputError::MissingBasePrefix)
    );
    let too_many: Vec<Vec<u8>> = (0..=MAX_LAYER_IMPORTS)
        .map(|i| if i == 0 { Vec::new() } else { vec![i as u8] })
        .collect();
    let too_many_refs: Vec<_> = too_many.iter().map(Vec::as_slice).collect();
    assert_eq!(
        generate_int_multiplicative(&too_many_refs),
        Err(LayerInputError::TooManyImports {
            count: 65,
            maximum: 64
        })
    );
    for count in [4, 6] {
        let mut empty = vec![b"x".as_slice(); count];
        empty[count / 2] = b"";
        assert_eq!(
            generate_int_multiplicative(&empty),
            Err(LayerInputError::EmptyPrefixFile { index: count / 2 })
        );
        let files: Vec<Vec<u8>> = (0..count).map(|i| vec![i as u8 + 1]).collect();
        let refs: Vec<_> = files.iter().map(Vec::as_slice).collect();
        assert_eq!(
            generate_int_multiplicative(&refs),
            Err(LayerInputError::WrongMultiplicativePrefixLength { count, expected: 5 })
        );
    }
    let opaque = [
        b"opaque-0".as_slice(),
        b"opaque-1",
        b"opaque-2",
        b"opaque-3",
        b"opaque-4",
    ];
    let output = generate_int_multiplicative(&opaque).unwrap();
    let actual: Vec<_> = output
        .lines()
        .filter(|line| line.starts_with("import "))
        .collect();
    assert_eq!(
        actual,
        opaque
            .iter()
            .map(|f| format!("import sha256:{}", sha256_hex(f)))
            .collect::<Vec<_>>()
    );

    let mut reordered = base();
    reordered.swap(1, 2);
    let wrong_order = generate_int_multiplicative(&reordered).unwrap();
    let actual_base = load_base();
    assert!(matches!(
        read(
            actual_base.env,
            wrong_order.as_bytes(),
            &GateInputs {
                class: FileClass::Reviewed,
                expected_imports: base_digests(),
                ..GateInputs::default()
            }
        ),
        Err(PifError::ImportMismatch)
    ));
}
