//! Kernel acceptance and behavior tests for ADL core's polymorphic conditional.

use coding_adventures_sha256::sha256_hex;
use lean_kernel::pif::{read, FileClass, GateInputs, PifError};
use lean_kernel::{DeclKind, Environment, Name};
use pif_check::printcheck::check_reviewed_file;
use pif_writer::{BinderInfo, Level, Writer};

const PIF_PRELUDE: &str = include_str!("../../../../specs/data/pif/prelude.pif");
const ADL_CORE: &str = include_str!("../../../../specs/data/pif/adl-core.pif");
const ADL_NAT: &str = include_str!("../../../../specs/data/pif/adl-nat.pif");

fn n(dotted: &str) -> Name {
    Name::from_dotted(dotted)
}

/// Read the reviewed PIF prelude before reading the first ADL layer.
fn read_pif_prelude() -> lean_kernel::pif::ReadReport {
    let gate = GateInputs {
        class: FileClass::Reviewed,
        ..GateInputs::default()
    };
    read(Environment::new(), PIF_PRELUDE.as_bytes(), &gate)
        .expect("the PIF prelude is kernel-checked")
}

/// Read the reviewed base and the new reviewed layer in their exact import order.
fn read_adl_core() -> lean_kernel::pif::ReadReport {
    let prelude_digest = sha256_hex(PIF_PRELUDE.as_bytes());
    let prelude = read_pif_prelude();
    let layer_gate = GateInputs {
        class: FileClass::Reviewed,
        expected_imports: vec![prelude_digest],
        ..GateInputs::default()
    };
    read(prelude.env, ADL_CORE.as_bytes(), &layer_gate)
        .expect("the ADL core layer imports the PIF prelude and is kernel-checked")
}

fn read_adl_nat() -> lean_kernel::pif::ReadReport {
    let prelude_digest = sha256_hex(PIF_PRELUDE.as_bytes());
    let core_digest = sha256_hex(ADL_CORE.as_bytes());
    let core = read_adl_core();
    let layer_gate = GateInputs {
        class: FileClass::Reviewed,
        expected_imports: vec![prelude_digest, core_digest],
        ..GateInputs::default()
    };
    read(core.env, ADL_NAT.as_bytes(), &layer_gate)
        .expect("the ADL Nat layer imports the exact preceding prefix and is kernel-checked")
}

#[test]
fn committed_layer_is_exactly_the_generator_output() {
    assert_eq!(ADL_CORE, adl_prelude::generate(PIF_PRELUDE.as_bytes()));
    assert_eq!(
        sha256_hex(ADL_CORE.as_bytes()),
        "e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd"
    );
}

#[test]
fn committed_nat_layer_is_exactly_the_generator_output_with_both_prior_imports() {
    assert_eq!(
        ADL_NAT,
        adl_prelude::generate_nat(PIF_PRELUDE.as_bytes(), ADL_CORE.as_bytes())
    );
    let prelude_digest = sha256_hex(PIF_PRELUDE.as_bytes());
    let core_digest = sha256_hex(ADL_CORE.as_bytes());
    let imports: Vec<_> = ADL_NAT
        .lines()
        .filter(|line| line.starts_with("import "))
        .collect();
    assert_eq!(
        imports,
        vec![
            format!("import sha256:{prelude_digest}"),
            format!("import sha256:{core_digest}")
        ]
    );
}

#[test]
fn nat_layer_is_reviewed_and_exports_the_definition_and_four_equations() {
    let prelude = read_pif_prelude();
    let nat = read_adl_nat();
    let printed = check_reviewed_file(ADL_NAT.as_bytes(), &nat.env, &nat.decls)
        .expect("the ADL Nat layer round-trips through the independent printer parser");
    assert!(printed.contains("def Adl.Nat.beq"));
    assert!(matches!(
        nat.env.get(&n("Adl.Nat.beq")).unwrap().kind,
        DeclKind::Definition { .. }
    ));
    for theorem_name in [
        "Adl.Nat.beq_zero_zero",
        "Adl.Nat.beq_zero_succ",
        "Adl.Nat.beq_succ_zero",
        "Adl.Nat.beq_succ_succ",
    ] {
        assert!(matches!(
            nat.env.get(&n(theorem_name)).unwrap().kind,
            DeclKind::Theorem { .. }
        ));
    }
    assert!(nat.goals.is_empty());
    let absent_prefix = GateInputs {
        class: FileClass::Reviewed,
        expected_imports: vec![sha256_hex(PIF_PRELUDE.as_bytes())],
        ..GateInputs::default()
    };
    assert!(read(read_adl_core().env, ADL_NAT.as_bytes(), &absent_prefix).is_err());
    let reordered_prefix = GateInputs {
        class: FileClass::Reviewed,
        expected_imports: vec![
            sha256_hex(ADL_CORE.as_bytes()),
            sha256_hex(PIF_PRELUDE.as_bytes()),
        ],
        ..GateInputs::default()
    };
    assert!(read(prelude.env, ADL_NAT.as_bytes(), &reordered_prefix).is_err());
}

#[test]
fn nat_equation_theorems_bind_the_four_independently_built_constructor_types() {
    let prelude_digest = sha256_hex(PIF_PRELUDE.as_bytes());
    let core_digest = sha256_hex(ADL_CORE.as_bytes());
    let nat_digest = sha256_hex(ADL_NAT.as_bytes());
    let mut writer = Writer::new("native", "adl-nat-equation-types 0.1")
        .expect("valid test profile")
        .ascii_names_only();
    writer.import(&prelude_digest).unwrap();
    writer.import(&core_digest).unwrap();
    writer.import(&nat_digest).unwrap();

    // These statements are built in a separate test writer from the serialized fixture and
    // the production generator. The imported theorem constants serve as proof terms, so the
    // kernel accepts each check only when its independently constructed binding type matches.
    let nat = constant(&mut writer, "Nat", &[]);
    let bool_type = constant(&mut writer, "Bool", &[]);
    let zero = constant(&mut writer, "Nat.zero", &[]);
    let succ = constant(&mut writer, "Nat.succ", &[]);
    let true_value = constant(&mut writer, "Bool.true", &[]);
    let false_value = constant(&mut writer, "Bool.false", &[]);
    let beq = constant(&mut writer, "Adl.Nat.beq", &[]);

    let beq_zero_zero = writer.app_many(beq, &[zero, zero]);
    let zero_zero = bool_equality_type(&mut writer, bool_type, beq_zero_zero, true_value);
    let proof = constant(&mut writer, "Adl.Nat.beq_zero_zero", &[]);
    let theorem = writer.name("Checks.beq_zero_zero_type").unwrap();
    writer.theorem(theorem, &[], zero_zero, proof).unwrap();

    let n = writer.var(0);
    let succ_n = writer.app(succ, n);
    let beq_zero_succ = writer.app_many(beq, &[zero, succ_n]);
    let body = bool_equality_type(&mut writer, bool_type, beq_zero_succ, false_value);
    let binder = writer.name("n").unwrap();
    let zero_succ = writer.pi(BinderInfo::Default, binder, nat, body);
    let proof = constant(&mut writer, "Adl.Nat.beq_zero_succ", &[]);
    let theorem = writer.name("Checks.beq_zero_succ_type").unwrap();
    writer.theorem(theorem, &[], zero_succ, proof).unwrap();

    let n = writer.var(0);
    let succ_n = writer.app(succ, n);
    let beq_succ_zero = writer.app_many(beq, &[succ_n, zero]);
    let body = bool_equality_type(&mut writer, bool_type, beq_succ_zero, false_value);
    let binder = writer.name("n").unwrap();
    let succ_zero = writer.pi(BinderInfo::Default, binder, nat, body);
    let proof = constant(&mut writer, "Adl.Nat.beq_succ_zero", &[]);
    let theorem = writer.name("Checks.beq_succ_zero_type").unwrap();
    writer.theorem(theorem, &[], succ_zero, proof).unwrap();

    let m = writer.var(1);
    let n = writer.var(0);
    let succ_m = writer.app(succ, m);
    let succ_n = writer.app(succ, n);
    let both_succ = writer.app_many(beq, &[succ_m, succ_n]);
    let beq_m_n = writer.app_many(beq, &[m, n]);
    let body = bool_equality_type(&mut writer, bool_type, both_succ, beq_m_n);
    let n_binder = writer.name("n").unwrap();
    let both_succ = writer.pi(BinderInfo::Default, n_binder, nat, body);
    let m_binder = writer.name("m").unwrap();
    let both_succ = writer.pi(BinderInfo::Default, m_binder, nat, both_succ);
    let proof = constant(&mut writer, "Adl.Nat.beq_succ_succ", &[]);
    let theorem = writer.name("Checks.beq_succ_succ_type").unwrap();
    writer.theorem(theorem, &[], both_succ, proof).unwrap();

    let gate = GateInputs {
        class: FileClass::ProofSide,
        expected_imports: vec![prelude_digest, core_digest, nat_digest],
        ..GateInputs::default()
    };
    let report = read(read_adl_nat().env, writer.to_text().as_bytes(), &gate)
        .expect("the four imported equation proofs inhabit their independently built types");
    assert!(report.goals.is_empty());
}

#[test]
fn kernel_rejects_a_false_universal_nat_equation_without_an_axiom() {
    let prelude_digest = sha256_hex(PIF_PRELUDE.as_bytes());
    let core_digest = sha256_hex(ADL_CORE.as_bytes());
    let nat_digest = sha256_hex(ADL_NAT.as_bytes());
    let mut writer = Writer::new("native", "adl-nat-negative 0.1")
        .expect("valid test profile")
        .ascii_names_only();
    writer.import(&prelude_digest).unwrap();
    writer.import(&core_digest).unwrap();
    writer.import(&nat_digest).unwrap();

    let nat = constant(&mut writer, "Nat", &[]);
    let bool_type = constant(&mut writer, "Bool", &[]);
    let zero = constant(&mut writer, "Nat.zero", &[]);
    let succ = constant(&mut writer, "Nat.succ", &[]);
    let true_value = constant(&mut writer, "Bool.true", &[]);
    let beq = constant(&mut writer, "Adl.Nat.beq", &[]);
    let eq_level = writer.level_succ(Level::ZERO);
    let eq = constant(&mut writer, "Eq", &[eq_level]);
    let refl = constant(&mut writer, "Eq.refl", &[eq_level]);
    let zero_index = writer.var(0);
    let successor = writer.app(succ, zero_index);
    let actual = writer.app_many(beq, &[zero, successor]);
    let statement = writer.app_many(eq, &[bool_type, actual, true_value]);
    let proof = writer.app_many(refl, &[bool_type, true_value]);
    let theorem = writer.name("Checks.false_zero_succ").unwrap();
    let statement_binder = writer.name("n").unwrap();
    let statement = writer.pi(BinderInfo::Default, statement_binder, nat, statement);
    let proof_binder = writer.name("n").unwrap();
    let proof = writer.lam(BinderInfo::Default, proof_binder, nat, proof);
    writer.theorem(theorem, &[], statement, proof).unwrap();

    let gate = GateInputs {
        expected_imports: vec![prelude_digest, core_digest, nat_digest],
        ..GateInputs::default()
    };
    let result = read(read_adl_nat().env, writer.to_text().as_bytes(), &gate);
    assert!(matches!(result, Err(PifError::Kernel(_))));
}

#[test]
fn kernel_accepts_the_declared_nat_beq_signature() {
    let prelude_digest = sha256_hex(PIF_PRELUDE.as_bytes());
    let core_digest = sha256_hex(ADL_CORE.as_bytes());
    let nat_digest = sha256_hex(ADL_NAT.as_bytes());
    let mut writer = Writer::new("native", "adl-nat-signature 0.1")
        .expect("valid test profile")
        .ascii_names_only();
    writer.import(&prelude_digest).unwrap();
    writer.import(&core_digest).unwrap();
    writer.import(&nat_digest).unwrap();

    let nat = constant(&mut writer, "Nat", &[]);
    let bool_type = constant(&mut writer, "Bool", &[]);
    let beq = constant(&mut writer, "Adl.Nat.beq", &[]);
    let eq_level = writer.level_succ(Level::ZERO);
    let eq = constant(&mut writer, "Eq", &[eq_level]);
    let refl = constant(&mut writer, "Eq.refl", &[eq_level]);
    let right_type_name = writer.name("right").unwrap();
    let right_type = writer.pi(BinderInfo::Default, right_type_name, nat, bool_type);
    let left_type_name = writer.name("left").unwrap();
    let signature = writer.pi(BinderInfo::Default, left_type_name, nat, right_type);
    let statement = writer.app_many(eq, &[signature, beq, beq]);
    let proof = writer.app_many(refl, &[signature, beq]);
    let theorem = writer.name("Checks.nat_beq_signature").unwrap();
    writer.theorem(theorem, &[], statement, proof).unwrap();

    let gate = GateInputs {
        expected_imports: vec![prelude_digest, core_digest, nat_digest],
        ..GateInputs::default()
    };
    read(read_adl_nat().env, writer.to_text().as_bytes(), &gate)
        .expect("Nat.beq has type Nat -> Nat -> Bool");
}

fn constant(writer: &mut Writer, dotted: &str, levels: &[Level]) -> pif_writer::Expr {
    let name = writer.name(dotted).unwrap();
    writer.constant(name, levels)
}

fn bool_equality_type(
    writer: &mut Writer,
    bool_type: pif_writer::Expr,
    left: pif_writer::Expr,
    right: pif_writer::Expr,
) -> pif_writer::Expr {
    let level = writer.level_succ(Level::ZERO);
    let eq = constant(writer, "Eq", &[level]);
    writer.app_many(eq, &[bool_type, left, right])
}

#[test]
fn layer_imports_the_exact_committed_prelude_and_declares_a_polymorphic_definition() {
    let digest = sha256_hex(PIF_PRELUDE.as_bytes());
    assert!(ADL_CORE
        .lines()
        .any(|line| line == format!("import sha256:{digest}")));
    let report = read_adl_core();
    assert_eq!(report.profile, ("native".into(), "adl-prelude 0.1".into()));
    let definition = report.env.get(&n("Adl.ite")).expect("Adl.ite is present");
    assert!(matches!(definition.kind, DeclKind::Definition { .. }));
    assert_eq!(definition.level_params, vec![n("u")]);
    assert!(report.goals.is_empty());
}

#[test]
fn committed_prelude_and_adl_layer_pass_the_reviewed_file_printer_check() {
    let prelude = read_pif_prelude();
    check_reviewed_file(PIF_PRELUDE.as_bytes(), &prelude.env, &prelude.decls)
        .expect("the committed PIF prelude round-trips through the independent printer parser");

    let adl = read_adl_core();
    let printed = check_reviewed_file(ADL_CORE.as_bytes(), &adl.env, &adl.decls)
        .expect("the committed ADL layer round-trips and agrees with the kernel");
    assert!(printed.contains("def Adl.ite"));
}

/// Start a claim-style file after the PIF and ADL prelude layers.
fn over_adl_core(
    build: impl FnOnce(&mut Writer),
) -> Result<lean_kernel::pif::ReadReport, PifError> {
    let prelude_digest = sha256_hex(PIF_PRELUDE.as_bytes());
    let adl_digest = sha256_hex(ADL_CORE.as_bytes());
    let mut writer = Writer::new("native", "adl-ite-checks 0.1")
        .expect("valid test profile")
        .ascii_names_only();
    writer.import(&prelude_digest).unwrap();
    writer.import(&adl_digest).unwrap();
    build(&mut writer);
    let gate = GateInputs {
        expected_imports: vec![prelude_digest, adl_digest],
        ..GateInputs::default()
    };
    read(read_adl_core().env, writer.to_text().as_bytes(), &gate)
}

fn call(w: &mut Writer, dotted: &str, args: &[pif_writer::Expr]) -> pif_writer::Expr {
    let name = w.name(dotted).unwrap();
    let function = w.constant(name, &[]);
    w.app_many(function, args)
}

fn apply(
    w: &mut Writer,
    function: pif_writer::Expr,
    args: &[pif_writer::Expr],
) -> pif_writer::Expr {
    w.app_many(function, args)
}

/// State that one selected result is returned, with `Eq.refl` as its proof.
fn branch_law(
    w: &mut Writer,
    name: &str,
    universe: Level,
    result_type: pif_writer::Expr,
    condition: pif_writer::Expr,
    branches: (pif_writer::Expr, pif_writer::Expr),
    expected: pif_writer::Expr,
) {
    let ite_name = w.name("Adl.ite").unwrap();
    let ite = w.constant(ite_name, &[universe]);
    let (then_value, else_value) = branches;
    let actual = apply(w, ite, &[result_type, condition, then_value, else_value]);
    let eq_name = w.name("Eq").unwrap();
    let eq = w.constant(eq_name, &[universe]);
    let statement = apply(w, eq, &[result_type, actual, expected]);
    let refl_name = w.name("Eq.refl").unwrap();
    let refl = w.constant(refl_name, &[universe]);
    let proof = apply(w, refl, &[result_type, expected]);
    let theorem = w.name(name).unwrap();
    w.theorem(theorem, &[], statement, proof)
        .unwrap_or_else(|error| panic!("{name} must reduce by reflexivity: {error:?}"));
}

#[test]
fn true_and_false_branches_reduce_for_bool_nat_and_option() {
    let result = over_adl_core(|w| {
        let bool_type = call(w, "Bool", &[]);
        let false_value = call(w, "Bool.false", &[]);
        let true_value = call(w, "Bool.true", &[]);
        let universe_one = w.level_succ(Level::ZERO);
        branch_law(
            w,
            "Checks.bool_true",
            universe_one,
            bool_type,
            true_value,
            (true_value, false_value),
            true_value,
        );
        branch_law(
            w,
            "Checks.bool_false",
            universe_one,
            bool_type,
            false_value,
            (true_value, false_value),
            false_value,
        );

        let nat_type = call(w, "Nat", &[]);
        let zero = call(w, "Nat.zero", &[]);
        let one = call(w, "Nat.succ", &[zero]);
        branch_law(
            w,
            "Checks.nat_true",
            universe_one,
            nat_type,
            true_value,
            (one, zero),
            one,
        );
        branch_law(
            w,
            "Checks.nat_false",
            universe_one,
            nat_type,
            false_value,
            (one, zero),
            zero,
        );

        let option_name = w.name("Option").unwrap();
        let option = w.constant(option_name, &[Level::ZERO]);
        let option_bool = w.app(option, bool_type);
        let none_name = w.name("Option.none").unwrap();
        let none = w.constant(none_name, &[Level::ZERO]);
        let none = w.app(none, bool_type);
        let some_name = w.name("Option.some").unwrap();
        let some = w.constant(some_name, &[Level::ZERO]);
        let some = apply(w, some, &[bool_type, true_value]);
        branch_law(
            w,
            "Checks.option_true",
            universe_one,
            option_bool,
            true_value,
            (some, none),
            some,
        );
        branch_law(
            w,
            "Checks.option_false",
            universe_one,
            option_bool,
            false_value,
            (some, none),
            none,
        );

        // `Sort 1` is in `Sort 2`, so this instance exercises the next universe:
        // its branch values are types rather than ordinary Bool/Nat values.
        let sort_one = w.level_succ(Level::ZERO);
        let sort_two = w.level_succ(sort_one);
        let type_type = w.sort(sort_one);
        let bool_as_value = call(w, "Bool", &[]);
        let nat_as_value = call(w, "Nat", &[]);
        branch_law(
            w,
            "Checks.type_true",
            sort_two,
            type_type,
            true_value,
            (bool_as_value, nat_as_value),
            bool_as_value,
        );
        branch_law(
            w,
            "Checks.type_false",
            sort_two,
            type_type,
            false_value,
            (bool_as_value, nat_as_value),
            nat_as_value,
        );
    })
    .unwrap_or_else(|error| panic!("branch theorems must check: {error:?}"));
    assert_eq!(result.goals.len(), 0);
    assert_eq!(result.decls.len(), 8);
}

#[test]
fn kernel_rejects_a_theorem_that_assumes_the_opposite_false_branch() {
    let result = over_adl_core(|w| {
        let bool_type = call(w, "Bool", &[]);
        let false_value = call(w, "Bool.false", &[]);
        let true_value = call(w, "Bool.true", &[]);
        let ite_name = w.name("Adl.ite").unwrap();
        let universe_one = w.level_succ(Level::ZERO);
        let ite = w.constant(ite_name, &[universe_one]);
        let actual = apply(w, ite, &[bool_type, false_value, true_value, false_value]);
        let one = w.level_succ(Level::ZERO);
        let eq_name = w.name("Eq").unwrap();
        let eq = w.constant(eq_name, &[one]);
        let statement = apply(w, eq, &[bool_type, actual, true_value]);
        let refl_name = w.name("Eq.refl").unwrap();
        let refl = w.constant(refl_name, &[one]);
        let proof = apply(w, refl, &[bool_type, true_value]);
        let theorem = w.name("Checks.wrong_false_branch").unwrap();
        w.theorem(theorem, &[], statement, proof)
            .expect("the malformed proof is valid PIF text");
    });
    assert!(
        matches!(result, Err(PifError::Kernel(_))),
        "the kernel must reject the false-branch theorem"
    );
}
