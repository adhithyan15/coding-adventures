use lean_kernel::pif::{read, GateInputs};
use lean_kernel::{
    Binder, BinderInfo, ConstructorDecl, Declaration, Environment, Expr, InductiveDecl,
    InductiveTypeDecl, KernelError, Level, Name, ReducibilityHints,
};

const PRELUDE: &[u8] = include_bytes!("../../../../specs/data/pif/prelude.pif");

fn n(s: &str) -> Name {
    Name::from_dotted(s)
}

fn prelude() -> Environment {
    read(Environment::new(), PRELUDE, &GateInputs::default())
        .expect("the checked-in PIF prelude")
        .env
}

fn repeat(st: &mut lean_kernel::ExprStore, head: Expr, base: Expr, count: usize) -> Expr {
    (0..count).fold(base, |arg, _| st.app(head, arg))
}

fn add_generic_unary_inductive(env: &mut Environment) {
    let st = &mut env.store;
    let sort = st.sort(&Level::of_nat(1));
    let carrier = st.constant(&n("Chain"), &[]);
    let zero = ConstructorDecl {
        name: n("Chain.zero"),
        ty: carrier,
    };
    let domain = carrier;
    let succ_ty = st.pi(
        lean_kernel::Binder {
            name: n("previous"),
            info: lean_kernel::BinderInfo::Default,
        },
        domain,
        domain,
    );
    env.add_inductive(InductiveDecl {
        level_params: vec![],
        num_params: 0,
        types: vec![InductiveTypeDecl {
            name: n("Chain"),
            ty: sort,
            ctors: vec![
                zero,
                ConstructorDecl {
                    name: n("Chain.step"),
                    ty: succ_ty,
                },
            ],
        }],
    })
    .expect("the generic unary inductive is valid");
}

fn add_chain_identity(env: &mut Environment) {
    let st = &mut env.store;
    let carrier = st.constant(&n("Chain"), &[]);
    let binder = Binder {
        name: n("value"),
        info: BinderInfo::Default,
    };
    let function_type = st.pi(binder.clone(), carrier, carrier);
    let id = st.fresh_fvar_id();
    let value = st.fvar(id);
    let body = st.abstract_fvars(value, &[id]);
    let function_value = st.lam(binder, carrier, body);
    env.add_declaration(Declaration::definition(
        n("Chain.identity"),
        vec![],
        function_type,
        function_value,
        ReducibilityHints::Abbrev,
    ))
    .expect("the identity definition is valid");
}

fn add_indexed_unary_inductive(env: &mut Environment) {
    let st = &mut env.store;
    let nat = st.constant(&n("Nat"), &[]);
    let type1 = st.sort(&Level::of_nat(1));
    let family_ty = st.pi(
        Binder {
            name: n("index"),
            info: BinderInfo::Default,
        },
        nat,
        type1,
    );
    let index_id = st.fresh_fvar_id();
    let index = st.fvar(index_id);
    let family = st.constant(&n("Idx"), &[]);
    let result = st.app(family, index);
    let result = st.abstract_fvars(result, &[index_id]);
    let constructor_ty = st.pi(
        Binder {
            name: n("value"),
            info: BinderInfo::Default,
        },
        nat,
        result,
    );
    env.add_inductive(InductiveDecl {
        level_params: vec![],
        num_params: 0,
        types: vec![InductiveTypeDecl {
            name: n("Idx"),
            ty: family_ty,
            ctors: vec![ConstructorDecl {
                name: n("Idx.mk"),
                ty: constructor_ty,
            }],
        }],
    })
    .expect("the indexed unary inductive is valid");
}

#[test]
fn pif_prelude_nat_succ_chain_infers_with_default_limits() {
    let mut env = prelude();
    let nat = env.store.constant(&n("Nat"), &[]);
    let zero = env.store.constant(&n("Nat.zero"), &[]);
    let succ = env.store.constant(&n("Nat.succ"), &[]);
    let term = repeat(&mut env.store, succ, zero, 255);
    assert_eq!(env.type_checker(&[]).infer(term).unwrap(), nat);
}

#[test]
fn generic_unary_constructor_chain_infers_without_a_name_special_case() {
    let mut env = prelude();
    add_generic_unary_inductive(&mut env);
    let carrier = env.store.constant(&n("Chain"), &[]);
    let zero = env.store.constant(&n("Chain.zero"), &[]);
    let step = env.store.constant(&n("Chain.step"), &[]);
    let term = repeat(&mut env.store, step, zero, 255);
    assert_eq!(env.type_checker(&[]).infer(term).unwrap(), carrier);
}

#[test]
fn cached_prefixes_are_incremental_and_nonmatching_application_bases_are_inferred() {
    let mut env = prelude();
    add_generic_unary_inductive(&mut env);
    add_chain_identity(&mut env);
    let carrier = env.store.constant(&n("Chain"), &[]);
    let zero = env.store.constant(&n("Chain.zero"), &[]);
    let step = env.store.constant(&n("Chain.step"), &[]);
    let mut prefixes = Vec::new();
    let mut term = zero;
    for _ in 0..300 {
        term = env.store.app(step, term);
        prefixes.push(term);
    }
    let limits = lean_kernel::Limits {
        max_steps: 4096,
        ..lean_kernel::Limits::default()
    };
    let mut checker = env.type_checker(&[]).with_limits(limits);
    for prefix in prefixes {
        assert_eq!(checker.infer(prefix).unwrap(), carrier);
    }
    drop(checker);

    let identity = env.store.constant(&n("Chain.identity"), &[]);
    let valid_nonmatching_base = env.store.app(identity, zero);
    let term = repeat(&mut env.store, step, valid_nonmatching_base, 255);
    let limits = lean_kernel::Limits {
        max_call_depth: 8,
        ..lean_kernel::Limits::default()
    };
    assert_eq!(
        env.type_checker(&[])
            .with_limits(limits)
            .infer(term)
            .unwrap(),
        carrier
    );
}

#[test]
fn scheduled_chain_checks_each_argument_and_rejects_bad_levels() {
    let mut env = prelude();
    let before = env.len();
    let bool_false = env.store.constant(&n("Bool.false"), &[]);
    let succ = env.store.constant(&n("Nat.succ"), &[]);
    let ill_typed = repeat(&mut env.store, succ, bool_false, 2);
    let nat = env.store.constant(&n("Nat"), &[]);
    let rejected = Declaration::definition(
        n("Bad.nested"),
        vec![],
        nat,
        ill_typed,
        ReducibilityHints::Abbrev,
    );
    let rejected_result = env.add_declaration(rejected);
    assert!(
        matches!(rejected_result, Err(KernelError::TypeMismatch { .. })),
        "unexpected rejection: {rejected_result:?}"
    );
    assert_eq!(env.len(), before, "a rejected declaration is not inserted");

    let malformed_succ = env.store.constant(&n("Nat.succ"), &[Level::zero()]);
    let zero = env.store.constant(&n("Nat.zero"), &[]);
    let malformed = repeat(&mut env.store, malformed_succ, zero, 2);
    assert!(matches!(
        env.type_checker(&[]).infer(malformed),
        Err(KernelError::LevelArityMismatch { .. })
    ));
}

#[test]
fn indexed_constructor_chain_checks_dependent_result_at_each_layer() {
    let mut env = prelude();
    add_indexed_unary_inductive(&mut env);
    let nat = env.store.constant(&n("Nat"), &[]);
    let zero = env.store.constant(&n("Nat.zero"), &[]);
    let make = env.store.constant(&n("Idx.mk"), &[]);
    let one = env.store.app(make, zero);
    let two = env.store.app(make, one);
    let idx = env.store.constant(&n("Idx"), &[]);
    let expected = env.store.app(idx, zero);

    let mut checker = env.type_checker(&[]);
    assert!(matches!(
        checker.infer(two),
        Err(KernelError::TypeMismatch {
            expected: found_expected,
            found: found_actual,
        }) if found_expected == nat && found_actual == expected
    ));
    assert_eq!(checker.infer(one).unwrap(), expected);
    assert!(matches!(
        checker.infer(two),
        Err(KernelError::TypeMismatch { .. })
    ));
}

#[test]
fn scheduled_chain_still_obeys_structural_and_work_limits() {
    let mut env = prelude();
    let zero = env.store.constant(&n("Nat.zero"), &[]);
    let succ = env.store.constant(&n("Nat.succ"), &[]);
    let term = repeat(&mut env.store, succ, zero, 20);
    for limits in [
        lean_kernel::Limits {
            max_term_depth: 10,
            ..lean_kernel::Limits::default()
        },
        lean_kernel::Limits {
            max_steps: 10,
            ..lean_kernel::Limits::default()
        },
        lean_kernel::Limits {
            max_call_depth: 1,
            ..lean_kernel::Limits::default()
        },
    ] {
        assert!(matches!(
            env.type_checker(&[]).with_limits(limits).infer(term),
            Err(KernelError::ResourceLimit(_))
        ));
    }
    assert_eq!(lean_kernel::Limits::default().max_call_depth, 200);
}
