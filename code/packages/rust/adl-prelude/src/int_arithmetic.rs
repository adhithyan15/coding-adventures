//! Private Stage A1 preparation for the complete Int additive PIF layer.
//!
//! These builders are compiled only by tests in A1. A2 will expose one complete
//! producer that calls the same definitions and then appends `add` and `sub`.

use super::*;

/// Emit the ephemeral D/neg prefix from the exact four B4 members.
fn generate_d_neg(base: [&[u8]; 4]) -> String {
    let mut writer = Writer::new("native", "adl-int-additive 0.1").expect("valid PIF profile");
    for member in base {
        writer
            .import(&sha256_hex(member))
            .expect("the SHA-256 digest is canonical lowercase hex");
    }
    let mut g = Generator { writer };
    sub_nat_nat(&mut g);
    sub_nat_nat_equations(&mut g);
    int_neg(&mut g);
    int_neg_equations(&mut g);
    g.writer.to_text()
}

/// Compute signed natural difference by structural recursion on its first Nat.
fn sub_nat_nat(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let rec = g.constant("Nat.rec", std::slice::from_ref(&rec_level));

    // The inner constant-Int recursion has one unused induction value in its
    // successor branch; retaining that binder is required by Nat.rec's shape.
    let inner_motive = g.lam("inner_zero", nat, int);
    let zero_case = g.app(of_nat, &[zero]);
    let predecessor = g.var(1);
    let successor_case = g.app(neg_succ, &[predecessor]);
    let successor_case = g.lam("inner_ih", int, successor_case);
    let successor_case = g.lam("inner_predecessor", nat, successor_case);
    let zero_row = g.app(rec, &[inner_motive, zero_case, successor_case]);

    // For a positive left input, the outer induction hypothesis computes the
    // result for the left predecessor and the current right input.
    let successor_row = {
        let m = g.var(1);
        let next_m = g.app(succ, &[m]);
        let zero_case = g.app(of_nat, &[next_m]);
        let predecessor = g.var(1);
        let ih = g.var(2);
        let succ_value = g.app(ih, &[predecessor]);
        let succ_case = g.lam("inner_ih", int, succ_value);
        let succ_case = g.lam("inner_predecessor", nat, succ_case);
        let motive = g.lam("inner_zero", nat, int);
        let inner = g.app(rec, &[motive, zero_case, succ_case]);
        let ih_type = g.pi("right", nat, int);
        let with_ih = g.lam("outer_ih", ih_type, inner);
        g.lam("outer_predecessor", nat, with_ih)
    };

    let motive = {
        let right_type = g.pi("right", nat, int);
        g.lam("left", nat, right_type)
    };
    let value = g.app(rec, &[motive, zero_row, successor_row]);
    let right_type = g.pi("right", nat, int);
    let ty = g.pi("left", nat, right_type);
    let definition = g.name("Adl.Int.subNatNat");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .expect("subNatNat is structurally recursive over Nat");
}

/// State the four universal constructor equations for signed natural difference.
fn sub_nat_nat_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let difference = g.constant("Adl.Int.subNatNat", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let left = g.app(difference, &[zero, zero]);
    let right = g.app(of_nat, &[zero]);
    let ty = equality(g, int, left, right);
    let proof = g.app(refl, &[int, right]);
    theorem(g, "Adl.Int.subNatNat_zero_zero", ty, proof);

    let predecessor = g.var(0);
    let next = g.app(succ, &[predecessor]);
    let left = g.app(difference, &[zero, next]);
    let right = g.app(neg_succ, &[predecessor]);
    let body = equality(g, int, left, right);
    let ty = g.pi("right_predecessor", nat, body);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("right_predecessor", nat, proof);
    theorem(g, "Adl.Int.subNatNat_zero_succ", ty, proof);

    let predecessor = g.var(0);
    let next = g.app(succ, &[predecessor]);
    let left = g.app(difference, &[next, zero]);
    let right = g.app(of_nat, &[next]);
    let body = equality(g, int, left, right);
    let ty = g.pi("left_predecessor", nat, body);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("left_predecessor", nat, proof);
    theorem(g, "Adl.Int.subNatNat_succ_zero", ty, proof);

    let left_predecessor = g.var(1);
    let right_predecessor = g.var(0);
    let next_left = g.app(succ, &[left_predecessor]);
    let next_right = g.app(succ, &[right_predecessor]);
    let left = g.app(difference, &[next_left, next_right]);
    let right = g.app(difference, &[left_predecessor, right_predecessor]);
    let body = equality(g, int, left, right);
    let with_right = g.pi("right_predecessor", nat, body);
    let ty = g.pi("left_predecessor", nat, with_right);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("right_predecessor", nat, proof);
    let proof = g.lam("left_predecessor", nat, proof);
    theorem(g, "Adl.Int.subNatNat_succ_succ", ty, proof);
}

/// Negate both Int constructors, using Nat recursion for the positive payload.
fn int_neg(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let rec_level = g.writer.level_succ(Level::ZERO);
    let nat_rec = g.constant("Nat.rec", std::slice::from_ref(&rec_level));
    let int_rec = g.constant("Int.rec", std::slice::from_ref(&rec_level));

    let positive_case = {
        let predecessor = g.var(1);
        let negative = g.app(neg_succ, &[predecessor]);
        let successor = g.lam("unused_ih", int, negative);
        let successor = g.lam("positive_predecessor", nat, successor);
        let zero_value = g.app(of_nat, &[zero]);
        let motive = g.lam("positive_zero", nat, int);
        g.app(nat_rec, &[motive, zero_value, successor])
    };
    let negative_case = {
        let predecessor = g.var(0);
        let next = g.app(succ, &[predecessor]);
        let positive = g.app(of_nat, &[next]);
        g.lam("negative_predecessor", nat, positive)
    };
    let motive = g.lam("integer", int, int);
    let major = g.var(0);
    let value = g.app(int_rec, &[motive, positive_case, negative_case, major]);
    let value = g.lam("integer", int, value);
    let ty = g.pi("integer", int, int);
    let definition = g.name("Adl.Int.neg");
    g.writer
        .definition(definition, &[], ty, value, Hint::Regular(1))
        .expect("neg is structurally recursive over Int and Nat");
}

/// State the three universal constructor equations for Int negation.
fn int_neg_equations(g: &mut Generator) {
    let nat = g.constant("Nat", &[]);
    let int = g.constant("Int", &[]);
    let zero = g.constant("Nat.zero", &[]);
    let succ = g.constant("Nat.succ", &[]);
    let of_nat = g.constant("Int.ofNat", &[]);
    let neg_succ = g.constant("Int.negSucc", &[]);
    let neg = g.constant("Adl.Int.neg", &[]);
    let eq_level = g.writer.level_succ(Level::ZERO);
    let refl = g.constant("Eq.refl", std::slice::from_ref(&eq_level));

    let positive_zero = g.app(of_nat, &[zero]);
    let left = g.app(neg, &[positive_zero]);
    let ty = equality(g, int, left, positive_zero);
    let proof = g.app(refl, &[int, positive_zero]);
    theorem(g, "Adl.Int.neg_ofNat_zero", ty, proof);

    let predecessor = g.var(0);
    let next = g.app(succ, &[predecessor]);
    let positive = g.app(of_nat, &[next]);
    let left = g.app(neg, &[positive]);
    let right = g.app(neg_succ, &[predecessor]);
    let body = equality(g, int, left, right);
    let ty = g.pi("predecessor", nat, body);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("predecessor", nat, proof);
    theorem(g, "Adl.Int.neg_ofNat_succ", ty, proof);

    let predecessor = g.var(0);
    let negative = g.app(neg_succ, &[predecessor]);
    let next = g.app(succ, &[predecessor]);
    let right = g.app(of_nat, &[next]);
    let left = g.app(neg, &[negative]);
    let body = equality(g, int, left, right);
    let ty = g.pi("predecessor", nat, body);
    let proof = g.app(refl, &[int, right]);
    let proof = g.lam("predecessor", nat, proof);
    theorem(g, "Adl.Int.neg_negSucc", ty, proof);
}

fn equality(g: &mut Generator, carrier: Expr, left: Expr, right: Expr) -> Expr {
    let level = g.writer.level_succ(Level::ZERO);
    let eq = g.constant("Eq", std::slice::from_ref(&level));
    g.app(eq, &[carrier, left, right])
}

fn theorem(g: &mut Generator, dotted: &str, ty: Expr, proof: Expr) {
    let name = g.name(dotted);
    g.writer
        .theorem(name, &[], ty, proof)
        .expect("the arithmetic constructor equation is definitionally true");
}

#[cfg(test)]
mod tests {
    use super::*;
    use lean_kernel::pif::{read, FileClass, GateInputs, PifError};
    use lean_kernel::{DeclKind, KernelError, Name};
    use pif_check::chain::{load_chain, LoadOptions};
    use pif_check::control::{ChainEntry, Role};
    use pif_check::footprint::footprint;
    use pif_check::printcheck::check_reviewed_file;
    use pif_check::resolver::{MemSource, Resolver};

    const PRELUDE: &[u8] = include_bytes!("../../../../specs/data/pif/prelude.pif");
    const ADL_CORE: &[u8] = include_bytes!("../../../../specs/data/pif/adl-core.pif");
    const ADL_NAT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-nat.pif");
    const ADL_INT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-int.pif");

    fn base() -> [&'static [u8]; 4] {
        [PRELUDE, ADL_CORE, ADL_NAT, ADL_INT]
    }

    fn base_digests() -> Vec<String> {
        base().iter().map(|bytes| sha256_hex(bytes)).collect()
    }

    fn candidate() -> String {
        generate_d_neg(base())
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
                digest: pif_check::Digest::of(bytes),
            },
        ];
        load_chain(&Resolver::new(&source), &entries, &LoadOptions::default())
            .expect("the ordinary reader and kernel accept the ephemeral A1 file")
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
        let difference = constant(writer, "Adl.Int.subNatNat");
        let neg = constant(writer, "Adl.Int.neg");

        let right = pi(writer, "right", nat, int);
        let d_type = pi(writer, "left", nat, right);
        let neg_type = pi(writer, "integer", int, int);
        let mut expected = vec![("Adl.Int.subNatNat", d_type), ("Adl.Int.neg", neg_type)];

        let p0 = writer.app(of_nat, zero);
        let d00 = writer.app_many(difference, &[zero, zero]);
        expected.push(("Adl.Int.subNatNat_zero_zero", eq(writer, int, d00, p0)));

        let n = writer.var(0);
        let sn = writer.app(succ, n);
        let d0s = writer.app_many(difference, &[zero, sn]);
        let nn = writer.app(neg_succ, n);
        let body = eq(writer, int, d0s, nn);
        expected.push(("Adl.Int.subNatNat_zero_succ", pi(writer, "n", nat, body)));

        let m = writer.var(0);
        let sm = writer.app(succ, m);
        let ds0 = writer.app_many(difference, &[sm, zero]);
        let psm = writer.app(of_nat, sm);
        let body = eq(writer, int, ds0, psm);
        expected.push(("Adl.Int.subNatNat_succ_zero", pi(writer, "m", nat, body)));

        let m = writer.var(1);
        let n = writer.var(0);
        let sm = writer.app(succ, m);
        let sn = writer.app(succ, n);
        let dss = writer.app_many(difference, &[sm, sn]);
        let dmn = writer.app_many(difference, &[m, n]);
        let body = eq(writer, int, dss, dmn);
        let body = pi(writer, "n", nat, body);
        expected.push(("Adl.Int.subNatNat_succ_succ", pi(writer, "m", nat, body)));

        let p0 = writer.app(of_nat, zero);
        let neg_p0 = writer.app(neg, p0);
        expected.push(("Adl.Int.neg_ofNat_zero", eq(writer, int, neg_p0, p0)));

        let n = writer.var(0);
        let sn = writer.app(succ, n);
        let psn = writer.app(of_nat, sn);
        let neg_psn = writer.app(neg, psn);
        let nn = writer.app(neg_succ, n);
        let body = eq(writer, int, neg_psn, nn);
        expected.push(("Adl.Int.neg_ofNat_succ", pi(writer, "n", nat, body)));

        let n = writer.var(0);
        let nn = writer.app(neg_succ, n);
        let neg_nn = writer.app(neg, nn);
        let sn = writer.app(succ, n);
        let psn = writer.app(of_nat, sn);
        let body = eq(writer, int, neg_nn, psn);
        expected.push(("Adl.Int.neg_negSucc", pi(writer, "n", nat, body)));

        expected
    }

    fn proof_side_with_expected_types(candidate: &[u8]) -> String {
        let mut writer = Writer::new("native", "adl-int-d-neg-expected-types 0.1")
            .unwrap()
            .ascii_names_only();
        let digests = base_digests();
        let candidate_digest = sha256_hex(candidate);
        for digest in digests.iter().chain(std::iter::once(&candidate_digest)) {
            writer.import(digest).unwrap();
        }
        for (source, ty) in expected_types(&mut writer) {
            let actual = constant(&mut writer, source);
            let check = writer
                .name(&format!("Checks.{}", source.rsplit('.').next().unwrap()))
                .unwrap();
            let (statement, proof) = if matches!(source, "Adl.Int.subNatNat" | "Adl.Int.neg") {
                let statement = eq(&mut writer, ty, actual, actual);
                let refl_level = writer.level_succ(Level::ZERO);
                let refl = writer.name("Eq.refl").unwrap();
                let refl = writer.constant(refl, &[refl_level]);
                let proof = writer.app_many(refl, &[ty, actual]);
                (statement, proof)
            } else {
                (ty, actual)
            };
            writer.theorem(check, &[], statement, proof).unwrap();
        }
        writer.to_text()
    }

    fn read_type_probe(
        candidate: &[u8],
        probe: &[u8],
    ) -> Result<lean_kernel::pif::ReadReport, PifError> {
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
    fn ephemeral_file_has_exact_b4_imports_order_inventory_kinds_printer_and_footprints() {
        let generated = candidate();
        assert_eq!(generated, candidate(), "generation is deterministic");
        let imports: Vec<_> = generated
            .lines()
            .filter(|line| line.starts_with("import "))
            .collect();
        assert_eq!(
            imports,
            base_digests()
                .iter()
                .map(|digest| format!("import sha256:{digest}"))
                .collect::<Vec<_>>()
        );

        let loaded = load_candidate(generated.as_bytes());
        let candidate_file = loaded.files.last().unwrap();
        let expected_names = [
            "Adl.Int.subNatNat",
            "Adl.Int.subNatNat_zero_zero",
            "Adl.Int.subNatNat_zero_succ",
            "Adl.Int.subNatNat_succ_zero",
            "Adl.Int.subNatNat_succ_succ",
            "Adl.Int.neg",
            "Adl.Int.neg_ofNat_zero",
            "Adl.Int.neg_ofNat_succ",
            "Adl.Int.neg_negSucc",
        ];
        assert_eq!(
            candidate_file
                .decls
                .iter()
                .map(|declaration| declaration.name.to_string())
                .collect::<Vec<_>>(),
            expected_names.map(str::to_owned)
        );
        assert!(candidate_file.goals.is_empty());
        for definition in ["Adl.Int.subNatNat", "Adl.Int.neg"] {
            assert!(matches!(
                loaded.env.get(&name(definition)).unwrap().kind,
                DeclKind::Definition { .. }
            ));
        }
        for theorem in [
            "Adl.Int.subNatNat_zero_zero",
            "Adl.Int.subNatNat_zero_succ",
            "Adl.Int.subNatNat_succ_zero",
            "Adl.Int.subNatNat_succ_succ",
            "Adl.Int.neg_ofNat_zero",
            "Adl.Int.neg_ofNat_succ",
            "Adl.Int.neg_negSucc",
        ] {
            assert!(matches!(
                loaded.env.get(&name(theorem)).unwrap().kind,
                DeclKind::Theorem { .. }
            ));
        }
        for declaration in expected_names {
            assert!(footprint(&loaded, &name(declaration)).unwrap().is_empty());
        }
        check_reviewed_file(generated.as_bytes(), &loaded.env, &candidate_file.decls)
            .expect("the ephemeral D/neg file passes the reviewed-file printer");
    }

    #[test]
    fn seven_equations_and_both_definition_signatures_match_independent_types() {
        let generated = candidate();
        let probe = proof_side_with_expected_types(generated.as_bytes());
        read_type_probe(generated.as_bytes(), probe.as_bytes())
            .expect("all seven equation types and two signatures match independently built types");
    }

    #[test]
    fn d_and_neg_ground_cases_reduce_by_reflexivity() {
        let generated = candidate();
        let loaded = load_candidate(generated.as_bytes());
        let mut writer = Writer::new("native", "adl-int-d-neg-ground-checks 0.1").unwrap();
        let imports = base_digests()
            .into_iter()
            .chain(std::iter::once(sha256_hex(generated.as_bytes())))
            .collect::<Vec<_>>();
        for digest in &imports {
            writer.import(digest).unwrap();
        }
        let int = constant(&mut writer, "Int");
        let zero = constant(&mut writer, "Nat.zero");
        let of_nat = constant(&mut writer, "Int.ofNat");
        let neg_succ = constant(&mut writer, "Int.negSucc");
        let difference = constant(&mut writer, "Adl.Int.subNatNat");
        let neg = constant(&mut writer, "Adl.Int.neg");
        let one = successor(&mut writer, zero);
        let two = successor(&mut writer, one);
        let p0 = writer.app(of_nat, zero);
        let n0 = writer.app(neg_succ, zero);
        let d00 = writer.app_many(difference, &[zero, zero]);
        let d12 = writer.app_many(difference, &[one, two]);
        let neg_p0 = writer.app(neg, p0);
        let eq_level = writer.level_succ(Level::ZERO);
        let refl = writer.name("Eq.refl").unwrap();
        let refl = writer.constant(refl, &[eq_level]);
        for (label, left, right) in [
            ("d_zero_zero", d00, p0),
            ("d_one_two", d12, n0),
            ("neg_positive_zero", neg_p0, p0),
        ] {
            let ty = eq(&mut writer, int, left, right);
            let proof = writer.app_many(refl, &[int, right]);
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
        .expect("the three specified ground cases reduce definitionally");
    }

    #[test]
    fn kernel_rejects_a_well_formed_forged_d_equation_as_type_mismatch() {
        let generated = candidate();
        let mut writer = Writer::new("native", "adl-int-d-neg-forged-equation 0.1")
            .unwrap()
            .ascii_names_only();
        for digest in base_digests()
            .into_iter()
            .chain(std::iter::once(sha256_hex(generated.as_bytes())))
        {
            writer.import(&digest).unwrap();
        }
        let nat = constant(&mut writer, "Nat");
        let int = constant(&mut writer, "Int");
        let zero = constant(&mut writer, "Nat.zero");
        let succ = constant(&mut writer, "Nat.succ");
        let of_nat = constant(&mut writer, "Int.ofNat");
        let difference = constant(&mut writer, "Adl.Int.subNatNat");
        let n = writer.var(0);
        let sn = writer.app(succ, n);
        let lhs = writer.app_many(difference, &[zero, sn]);
        let wrong_rhs = writer.app(of_nat, zero);
        let ty = eq(&mut writer, int, lhs, wrong_rhs);
        let ty = pi(&mut writer, "n", nat, ty);
        let refl = writer.name("Eq.refl").unwrap();
        let refl_level = writer.level_succ(Level::ZERO);
        let refl = writer.constant(refl, &[refl_level]);
        let proof = writer.app_many(refl, &[int, wrong_rhs]);
        let proof = lam(&mut writer, "n", nat, proof);
        let theorem = writer.name("Checks.forged_d_zero_succ").unwrap();
        writer.theorem(theorem, &[], ty, proof).unwrap();

        assert!(matches!(
            read_type_probe(generated.as_bytes(), writer.to_text().as_bytes()),
            Err(PifError::Kernel(KernelError::TypeMismatch { .. }))
        ));
    }
}
