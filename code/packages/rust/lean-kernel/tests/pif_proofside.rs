//! PIF-002b's proof-side boundary: retain library name freedom while refusing axioms,
//! goal constants, and claim records. These are reader tests, not gate-chain coverage.

mod pif_common;

use lean_kernel::pif::{FileClass, GateInputs, PifError as E};
use lean_kernel::{Environment, Expr, ExprStore, Name};
use pif_common::{err, ok, B};
use std::collections::HashSet;

fn n(s: &str) -> Name {
    Name::from_dotted(s)
}

fn proofside() -> GateInputs<'static> {
    GateInputs {
        class: FileClass::ProofSide,
        ..GateInputs::default()
    }
}

fn prop_unit(b: &mut B, name: &str) -> (usize, usize) {
    let ty = b.name(name);
    let intro = b.nstr(ty, "intro");
    let prop = b.sort(0);
    let ty_const = b.cnst(ty, &[]);
    b.line("inductive [] 0 1");
    b.line(&format!("itype {ty} {prop} 1"));
    b.line(&format!("ictor {intro} {ty_const}"));
    (ty, intro)
}

#[test]
fn proofside_accepts_non_ascii_names_and_kernel_checked_definitions_and_theorems() {
    let mut b = B::new();
    let (ty_name, _ctor_name) = b.unit_type("T");
    let ty = b.cnst(ty_name, &[]);
    let sort1 = b.lsucc(0);
    let type_type = b.sort(sort1);
    let alias = b.name("Δelta");
    *b.body.last_mut().expect("the name record") = format!("nstr {alias} 0 \"\\u{{394}}elta\"");
    b.def(alias, &[], type_type, ty, "@abbrev");
    let (truth, intro) = prop_unit(&mut b, "True");
    let theorem = b.name("proved");
    let truth_const = b.cnst(truth, &[]);
    let proof = b.cnst(intro, &[]);
    b.theorem(theorem, &[], truth_const, proof);
    let report = ok(&b.bytes(), &proofside());
    assert!(report.env.contains(&n("Δelta")));
    assert!(report.env.contains(&n("proved")));
    assert!(report.goals.is_empty());
}

#[test]
fn proofside_rejects_axioms_even_when_registry_would_accept_them() {
    let mut b = B::new();
    let name = b.name("Src.profile.assumed");
    let prop = b.sort(0);
    b.axiom(name, &[], prop);
    let allows_everything = |_: &Name, _: &[Name], _: Expr, _: &ExprStore| true;
    let gate = GateInputs {
        axiom_registry: Some(&allows_everything),
        ..proofside()
    };

    assert_eq!(err(&b.bytes(), &gate), E::AxiomNotAllowed);
}

#[test]
fn proofside_rejects_goal_constants_on_direct_and_derived_declarations() {
    for forbidden in ["NewGoal", "T", "T.mk", "T.rec"] {
        let mut b = B::new();
        if forbidden == "NewGoal" {
            let goal = b.name("NewGoal");
            let prop = b.sort(0);
            b.def(goal, &[], prop, prop, "@abbrev");
            assert_eq!(
                err(
                    &b.bytes(),
                    &GateInputs {
                        goal_constants: HashSet::from([n(forbidden)]),
                        ..proofside()
                    }
                ),
                E::GoalConstantRedeclared
            );
        } else {
            b.unit_type("T");
            let gate = GateInputs {
                goal_constants: HashSet::from([n(forbidden)]),
                ..proofside()
            };
            assert_eq!(
                err(&b.bytes(), &gate),
                E::GoalConstantRedeclared,
                "{forbidden}"
            );
        }
    }
}

#[test]
fn proofside_rejects_goal_records_while_claims_keep_them() {
    let mut b = B::new();
    let (truth, intro) = prop_unit(&mut b, "True");
    let theorem = b.name("proof");
    let tc = b.cnst(intro, &[]);
    // This theorem is valid and local; only the file class makes its following goal illegal.
    let theorem_ty = b.cnst(truth, &[]);
    b.theorem(theorem, &[], theorem_ty, tc);
    b.line(&format!(
        "goal \"claim\" {theorem} sha256:{}",
        "0123456789abcdef".repeat(4)
    ));
    let bytes = b.bytes();
    assert_eq!(err(&bytes, &proofside()), E::GoalRecordNotAllowed);
    let claim = GateInputs {
        class: FileClass::Claim,
        ..GateInputs::default()
    };
    let report = lean_kernel::pif::read(Environment::new(), &bytes, &claim).expect("claim");
    assert_eq!(report.goals.len(), 1);
}
