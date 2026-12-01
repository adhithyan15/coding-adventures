//! Kernel checks for the candidate append-only Int equality definition layer.

use coding_adventures_sha256::sha256_hex;
use lean_kernel::pif::{read, FileClass, GateInputs, PifError};
use lean_kernel::{DeclKind, Environment, KernelError, Name};
use pif_check::chain::{load_chain, LoadOptions};
use pif_check::control::{ChainEntry, Role};
use pif_check::footprint::footprint;
use pif_check::printcheck::check_reviewed_file;
use pif_check::resolver::{MemSource, Resolver};
use pif_writer::{BinderInfo, Level, Writer};

const PRELUDE: &[u8] = include_bytes!("../../../../specs/data/pif/prelude.pif");
const ADL_CORE: &[u8] = include_bytes!("../../../../specs/data/pif/adl-core.pif");
const ADL_NAT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-nat.pif");
const ADL_INT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-int.pif");
const ACCEPTED_INT_SHA256: &str =
    "683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac";

fn n(dotted: &str) -> Name {
    Name::from_dotted(dotted)
}

fn prefix() -> [&'static [u8]; 3] {
    [PRELUDE, ADL_CORE, ADL_NAT]
}

fn prefix_digests() -> Vec<String> {
    prefix().iter().map(|bytes| sha256_hex(bytes)).collect()
}

fn candidate() -> String {
    adl_prelude::generate_int(&prefix()).expect("the exact B3 prefix is valid")
}

/// Read B3 with the actual reviewed imports, independently of the producer.
fn read_prefix() -> lean_kernel::pif::ReadReport {
    let prelude = read(
        Environment::new(),
        PRELUDE,
        &GateInputs {
            class: FileClass::Reviewed,
            ..GateInputs::default()
        },
    )
    .expect("the committed PIF prelude is accepted");
    let digests = prefix_digests();
    let core = read(
        prelude.env,
        ADL_CORE,
        &GateInputs {
            class: FileClass::Reviewed,
            expected_imports: digests[..1].to_vec(),
            ..GateInputs::default()
        },
    )
    .expect("the core file imports the prelude");
    read(
        core.env,
        ADL_NAT,
        &GateInputs {
            class: FileClass::Reviewed,
            expected_imports: digests[..2].to_vec(),
            ..GateInputs::default()
        },
    )
    .expect("the Nat file imports the complete two-file prefix")
}

/// Load actual B3 followed by candidate bytes through the ordinary chain loader.
fn load_candidate(bytes: &[u8]) -> pif_check::chain::Loaded {
    let mut source = MemSource::default();
    for file in prefix().into_iter().chain(std::iter::once(bytes)) {
        source.add(file);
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
            digest: pif_check::Digest::of(bytes),
        },
    ];
    load_chain(&Resolver::new(&source), &entries, &LoadOptions::default())
        .expect("the ordinary reader/kernel chain accepts the candidate after B3")
}

fn constant(writer: &mut Writer, dotted: &str, levels: &[Level]) -> pif_writer::Expr {
    let name = writer.name(dotted).unwrap();
    writer.constant(name, levels)
}

fn pi(
    writer: &mut Writer,
    binder: &str,
    ty: pif_writer::Expr,
    body: pif_writer::Expr,
) -> pif_writer::Expr {
    let name = writer.name(binder).unwrap();
    writer.pi(BinderInfo::Default, name, ty, body)
}

fn lam(
    writer: &mut Writer,
    binder: &str,
    ty: pif_writer::Expr,
    body: pif_writer::Expr,
) -> pif_writer::Expr {
    let name = writer.name(binder).unwrap();
    writer.lam(BinderInfo::Default, name, ty, body)
}

fn add_universal_equation_check(
    writer: &mut Writer,
    theorem_name: &str,
    left_constructor: pif_writer::Expr,
    right_constructor: pif_writer::Expr,
    compare_nats: bool,
) {
    let nat = constant(writer, "Nat", &[]);
    let bool_type = constant(writer, "Bool", &[]);
    let int_beq = constant(writer, "Adl.Int.beq", &[]);
    let nat_beq = constant(writer, "Adl.Nat.beq", &[]);
    let false_value = constant(writer, "Bool.false", &[]);
    let eq_level = writer.level_succ(Level::ZERO);
    let eq = constant(writer, "Eq", &[eq_level]);

    let left_nat = writer.var(1);
    let right_nat = writer.var(0);
    let left = writer.app(left_constructor, left_nat);
    let right = writer.app(right_constructor, right_nat);
    let actual = writer.app_many(int_beq, &[left, right]);
    let expected = if compare_nats {
        writer.app_many(nat_beq, &[left_nat, right_nat])
    } else {
        false_value
    };
    let body = writer.app_many(eq, &[bool_type, actual, expected]);
    let binder_m = writer.name("m").unwrap();
    let body = writer.pi(BinderInfo::Default, binder_m, nat, body);
    let binder_n = writer.name("n").unwrap();
    let ty = writer.pi(BinderInfo::Default, binder_n, nat, body);
    let proof = constant(writer, theorem_name, &[]);
    let check = writer
        .name(&format!(
            "Checks.{}",
            theorem_name.rsplit('.').next().unwrap()
        ))
        .unwrap();
    writer.theorem(check, &[], ty, proof).unwrap();
}

#[test]
fn generated_candidate_matches_the_accepted_kat_and_has_exact_b3_imports() {
    let generated = candidate();
    assert_eq!(generated, candidate(), "generation is deterministic");
    assert_eq!(sha256_hex(generated.as_bytes()), ACCEPTED_INT_SHA256);
    let imports: Vec<_> = generated
        .lines()
        .filter(|line| line.starts_with("import "))
        .collect();
    assert_eq!(
        imports,
        prefix_digests()
            .iter()
            .map(|digest| format!("import sha256:{digest}"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn committed_int_fixture_is_exact_generator_output() {
    let generated = candidate();
    assert_eq!(generated.as_bytes(), ADL_INT);
    assert_eq!(sha256_hex(ADL_INT), ACCEPTED_INT_SHA256);
}

#[test]
fn actual_b3_reader_checks_exact_five_declarations_printer_and_empty_footprints() {
    let generated = candidate();
    let loaded = load_candidate(generated.as_bytes());
    let int_file = loaded.files.last().unwrap();
    assert_eq!(
        int_file
            .decls
            .iter()
            .map(|decl| decl.name.clone())
            .collect::<Vec<_>>(),
        vec![
            n("Adl.Int.beq"),
            n("Adl.Int.beq_ofNat_ofNat"),
            n("Adl.Int.beq_ofNat_negSucc"),
            n("Adl.Int.beq_negSucc_ofNat"),
            n("Adl.Int.beq_negSucc_negSucc"),
        ]
    );
    assert!(int_file.goals.is_empty());
    assert!(matches!(
        loaded.env.get(&n("Adl.Int.beq")).unwrap().kind,
        DeclKind::Definition { .. }
    ));
    for name in equation_names() {
        assert!(matches!(
            loaded.env.get(&n(name)).unwrap().kind,
            DeclKind::Theorem { .. }
        ));
        assert!(footprint(&loaded, &n(name)).unwrap().is_empty());
    }
    assert!(footprint(&loaded, &n("Adl.Int.beq")).unwrap().is_empty());
    assert!(!loaded.env.contains(&n("Adl.Int.beq_spec")));
    let printed = check_reviewed_file(generated.as_bytes(), &loaded.env, &int_file.decls)
        .expect("the generated member round-trips against the loaded B4 environment");
    assert!(printed.contains("def Adl.Int.beq"));
}

#[test]
fn all_four_universal_equation_types_and_int_signature_are_independent_checks() {
    let generated = candidate();
    let mut writer = Writer::new("native", "adl-int-equation-type-checks 0.1")
        .unwrap()
        .ascii_names_only();
    let digests = prefix_digests();
    let int_digest = sha256_hex(generated.as_bytes());
    for digest in digests.iter().chain(std::iter::once(&int_digest)) {
        writer.import(digest).unwrap();
    }

    let of_nat = constant(&mut writer, "Int.ofNat", &[]);
    let neg_succ = constant(&mut writer, "Int.negSucc", &[]);
    for (name, left, right, compare_nats) in [
        ("Adl.Int.beq_ofNat_ofNat", of_nat, of_nat, true),
        ("Adl.Int.beq_ofNat_negSucc", of_nat, neg_succ, false),
        ("Adl.Int.beq_negSucc_ofNat", neg_succ, of_nat, false),
        ("Adl.Int.beq_negSucc_negSucc", neg_succ, neg_succ, true),
    ] {
        add_universal_equation_check(&mut writer, name, left, right, compare_nats);
    }

    let int = constant(&mut writer, "Int", &[]);
    let bool_type = constant(&mut writer, "Bool", &[]);
    let int_beq = constant(&mut writer, "Adl.Int.beq", &[]);
    let int_to_bool = pi(&mut writer, "right", int, bool_type);
    let signature = pi(&mut writer, "left", int, int_to_bool);
    let eq_level = writer.level_succ(Level::ZERO);
    let eq = constant(&mut writer, "Eq", &[eq_level]);
    let refl = constant(&mut writer, "Eq.refl", &[eq_level]);
    let signature_eq = writer.app_many(eq, &[signature, int_beq, int_beq]);
    let proof = writer.app_many(refl, &[signature, int_beq]);
    let check = writer.name("Checks.int_beq_signature").unwrap();
    writer.theorem(check, &[], signature_eq, proof).unwrap();

    let gate = GateInputs {
        class: FileClass::ProofSide,
        expected_imports: digests
            .into_iter()
            .chain(std::iter::once(int_digest))
            .collect(),
        ..GateInputs::default()
    };
    read(
        load_candidate(generated.as_bytes()).env,
        writer.to_text().as_bytes(),
        &gate,
    )
    .expect("all independently built types match the generated theorem constants");
}

#[test]
fn signed_and_mixed_ground_cases_reduce_through_the_kernel() {
    let generated = candidate();
    let digests = prefix_digests();
    let int_digest = sha256_hex(generated.as_bytes());
    let mut writer = Writer::new("native", "adl-int-ground-checks 0.1").unwrap();
    for digest in digests.iter().chain(std::iter::once(&int_digest)) {
        writer.import(digest).unwrap();
    }
    let zero = constant(&mut writer, "Nat.zero", &[]);
    let succ = constant(&mut writer, "Nat.succ", &[]);
    let one = writer.app(succ, zero);
    let of_nat = constant(&mut writer, "Int.ofNat", &[]);
    let neg_succ = constant(&mut writer, "Int.negSucc", &[]);
    let beq = constant(&mut writer, "Adl.Int.beq", &[]);
    let bool_type = constant(&mut writer, "Bool", &[]);
    let true_value = constant(&mut writer, "Bool.true", &[]);
    let false_value = constant(&mut writer, "Bool.false", &[]);
    let eq_level = writer.level_succ(Level::ZERO);
    let eq = constant(&mut writer, "Eq", &[eq_level]);
    let refl = constant(&mut writer, "Eq.refl", &[eq_level]);
    let cases = [
        (of_nat, one, of_nat, one, true_value),
        (of_nat, zero, of_nat, one, false_value),
        (neg_succ, zero, neg_succ, zero, true_value),
        (neg_succ, zero, neg_succ, one, false_value),
        (of_nat, zero, neg_succ, zero, false_value),
        (neg_succ, zero, of_nat, zero, false_value),
    ];
    for (index, (left_ctor, left_nat, right_ctor, right_nat, expected)) in
        cases.into_iter().enumerate()
    {
        let left = writer.app(left_ctor, left_nat);
        let right = writer.app(right_ctor, right_nat);
        let result = writer.app_many(beq, &[left, right]);
        let ty = writer.app_many(eq, &[bool_type, result, expected]);
        let proof = writer.app_many(refl, &[bool_type, expected]);
        let name = writer.name(&format!("Checks.ground_{index}")).unwrap();
        writer.theorem(name, &[], ty, proof).unwrap();
    }
    read(
        load_candidate(generated.as_bytes()).env,
        writer.to_text().as_bytes(),
        &GateInputs {
            class: FileClass::ProofSide,
            expected_imports: digests
                .into_iter()
                .chain(std::iter::once(int_digest))
                .collect(),
            ..GateInputs::default()
        },
    )
    .expect("the nonnegative, negative and mixed branches compute as specified");
}

#[test]
fn kernel_rejects_both_forged_universal_mixed_constructor_true_equations() {
    let generated = candidate();
    let digests = prefix_digests();
    let int_digest = sha256_hex(generated.as_bytes());
    for (case, (left_name, right_name)) in [
        ("ofNat_negSucc", ("Int.ofNat", "Int.negSucc")),
        ("negSucc_ofNat", ("Int.negSucc", "Int.ofNat")),
    ] {
        let mut writer = Writer::new("native", "adl-int-forged-equation 0.1")
            .unwrap()
            .ascii_names_only();
        for digest in digests.iter().chain(std::iter::once(&int_digest)) {
            writer.import(digest).unwrap();
        }
        let nat = constant(&mut writer, "Nat", &[]);
        let bool_type = constant(&mut writer, "Bool", &[]);
        let int_beq = constant(&mut writer, "Adl.Int.beq", &[]);
        let left_constructor = constant(&mut writer, left_name, &[]);
        let right_constructor = constant(&mut writer, right_name, &[]);
        let true_value = constant(&mut writer, "Bool.true", &[]);
        let eq_level = writer.level_succ(Level::ZERO);
        let eq = constant(&mut writer, "Eq", &[eq_level]);
        let refl = constant(&mut writer, "Eq.refl", &[eq_level]);
        let left_payload = writer.var(1);
        let right_payload = writer.var(0);
        let left = writer.app(left_constructor, left_payload);
        let right = writer.app(right_constructor, right_payload);
        let actual = writer.app_many(int_beq, &[left, right]);
        let ty = writer.app_many(eq, &[bool_type, actual, true_value]);
        let ty = pi(&mut writer, "m", nat, ty);
        let ty = pi(&mut writer, "n", nat, ty);
        let proof = writer.app_many(refl, &[bool_type, true_value]);
        let proof = lam(&mut writer, "m", nat, proof);
        let proof = lam(&mut writer, "n", nat, proof);
        let name = writer.name(&format!("Checks.forged_{case}_true")).unwrap();
        writer.theorem(name, &[], ty, proof).unwrap();

        let result = read(
            load_candidate(generated.as_bytes()).env,
            writer.to_text().as_bytes(),
            &GateInputs {
                class: FileClass::ProofSide,
                expected_imports: digests
                    .iter()
                    .cloned()
                    .chain(std::iter::once(int_digest.clone()))
                    .collect(),
                ..GateInputs::default()
            },
        );
        assert!(matches!(
            result,
            Err(PifError::Kernel(KernelError::TypeMismatch { .. }))
        ));
    }
}

#[test]
fn generator_preserves_the_three_bounded_prefix_errors() {
    use adl_prelude::{LayerInputError, MAX_LAYER_IMPORTS};

    assert_eq!(
        adl_prelude::generate_int(&[]),
        Err(LayerInputError::MissingBasePrefix)
    );
    assert_eq!(
        adl_prelude::generate_int(&[b"base", b""]),
        Err(LayerInputError::EmptyPrefixFile { index: 1 })
    );
    let files: Vec<Vec<u8>> = (0..=MAX_LAYER_IMPORTS).map(|i| vec![i as u8, 1]).collect();
    let refs: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    assert_eq!(
        adl_prelude::generate_int(&refs),
        Err(LayerInputError::TooManyImports {
            count: 65,
            maximum: 64,
        })
    );
}

#[test]
fn generic_producer_accepts_one_and_sixty_four_opaque_ordered_buffers() {
    let single = b"caller-selected opaque base";
    let one_file = adl_prelude::generate_int(&[single]).unwrap();
    let one_imports: Vec<_> = one_file
        .lines()
        .filter(|line| line.starts_with("import "))
        .collect();
    assert_eq!(
        one_imports,
        vec![format!("import sha256:{}", sha256_hex(single))]
    );

    let files: Vec<Vec<u8>> = (0..adl_prelude::MAX_LAYER_IMPORTS)
        .map(|index| format!("caller-selected opaque member {index}").into_bytes())
        .collect();
    let refs: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    let full_prefix = adl_prelude::generate_int(&refs).unwrap();
    let imports: Vec<_> = full_prefix
        .lines()
        .filter(|line| line.starts_with("import "))
        .collect();
    assert_eq!(
        imports,
        files
            .iter()
            .map(|bytes| format!("import sha256:{}", sha256_hex(bytes)))
            .collect::<Vec<_>>()
    );
}

#[test]
fn actual_b3_reader_refuses_a_reordered_caller_prefix() {
    let wrong_order = adl_prelude::generate_int(&[PRELUDE, ADL_NAT, ADL_CORE]).unwrap();
    let error = read(
        read_prefix().env,
        wrong_order.as_bytes(),
        &GateInputs {
            class: FileClass::Reviewed,
            expected_imports: prefix_digests(),
            ..GateInputs::default()
        },
    )
    .err()
    .expect("the actual B3 reader must refuse reordered imports");
    assert!(matches!(error, PifError::ImportMismatch));
}

fn equation_names() -> [&'static str; 4] {
    [
        "Adl.Int.beq_ofNat_ofNat",
        "Adl.Int.beq_ofNat_negSucc",
        "Adl.Int.beq_negSucc_ofNat",
        "Adl.Int.beq_negSucc_negSucc",
    ]
}
