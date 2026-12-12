//! Shared real-chain fixture with structured-name keys in its loaded library environment.

use crate::chain::{load_chain, LoadOptions, Loaded};
use crate::control::{ChainEntry, Role};
use crate::cte::goal_digest;
use crate::digest::Digest;
use crate::goals::{check_goals, CheckedGoal};
use crate::resolver::{MemSource, Resolver};
use lean_kernel::pif::Kind;
use lean_kernel::{Name, NamePart};
use pif_writer::{Hint, Level, Writer};

pub(crate) struct Fixture {
    pub(crate) loaded: Loaded,
    pub(crate) goals: Vec<CheckedGoal>,
    pub(crate) string_three: Name,
    pub(crate) numeric_three: Name,
}

fn write_claim(imports: &[String], hints: &[String]) -> String {
    let mut writer = Writer::new("native", "closure-claim 0.1").unwrap();
    for digest in imports {
        writer.import(digest).unwrap();
    }
    let bool_name = writer.name("Bool").unwrap();
    let bool = writer.constant(bool_name, &[]);
    let helper_name = writer.name("Proof.helper").unwrap();
    let helper = writer.constant(helper_name, &[]);
    let type_name = writer.name("Lib.Type").unwrap();
    let proposition = writer.constant(type_name, &[]);
    let root_name = writer.name("Claim.root").unwrap();
    writer.theorem(root_name, &[], proposition, helper).unwrap();

    let option_name = writer.name("Option").unwrap();
    let option = writer.constant(option_name, &[Level::ZERO]);
    let option_bool = writer.app(option, bool);
    let none_name = writer.name("Option.none").unwrap();
    let none = writer.constant(none_name, &[Level::ZERO]);
    let none_bool = writer.app(none, bool);
    let level_one = writer.level_succ(Level::ZERO);
    let eq_name = writer.name("Eq").unwrap();
    let eq = writer.constant(eq_name, &[level_one]);
    let eq_option = writer.app(eq, option_bool);
    let option_eq_left = writer.app(eq_option, none_bool);
    let option_eq = writer.app(option_eq_left, none_bool);
    let refl_name = writer.name("Eq.refl").unwrap();
    let refl = writer.constant(refl_name, &[level_one]);
    let refl_option = writer.app(refl, option_bool);
    let refl_none = writer.app(refl_option, none_bool);
    let option_root_name = writer.name("Claim.option_root").unwrap();
    writer
        .theorem(option_root_name, &[], option_eq, refl_none)
        .unwrap();

    let nat_name = writer.name("Nat").unwrap();
    let nat = writer.constant(nat_name, &[]);
    let nat_zero_name = writer.name("Nat.zero").unwrap();
    let nat_zero = writer.constant(nat_zero_name, &[]);
    let eq_nat = writer.app(eq, nat);
    let nat_eq_left = writer.app(eq_nat, nat_zero);
    let nat_eq = writer.app(nat_eq_left, nat_zero);
    let refl_nat = writer.app(refl, nat);
    let refl_zero = writer.app(refl_nat, nat_zero);
    let nat_root_name = writer.name("Claim.nat_root").unwrap();
    writer
        .theorem(nat_root_name, &[], nat_eq, refl_zero)
        .unwrap();

    for ((id, theorem), hint) in [
        ("closure.root", "Claim.root"),
        ("closure.option", "Claim.option_root"),
        ("closure.nat", "Claim.nat_root"),
    ]
    .into_iter()
    .zip(hints.iter())
    {
        let theorem_name = writer.name(theorem).unwrap();
        writer.goal(id, theorem_name, hint).unwrap();
    }
    writer.to_text()
}

pub(crate) fn fixture() -> Fixture {
    let prelude = pif_prelude::generate();
    let prelude_digest = Digest::of(prelude.as_bytes());
    let prelude_hex = prelude_digest.hex();

    let mut library = Writer::new("native", "closure-library 0.1").unwrap();
    library.import(&prelude_hex).unwrap();
    let bool_name = library.name("Bool").unwrap();
    let bool_term = library.constant(bool_name, &[]);
    let sort_prop = library.sort(Level::ZERO);
    let true_name = library.name("Bool.true").unwrap();
    let true_term = library.constant(true_name, &[]);
    let level_one = library.level_succ(Level::ZERO);
    let eq_name = library.name("Eq").unwrap();
    let eq = library.constant(eq_name, &[level_one]);
    let eq_bool = library.app(eq, bool_term);
    let eq_bool_true = library.app(eq_bool, true_term);
    let proposition = library.app(eq_bool_true, true_term);
    let type_name = library.name("Lib.Type").unwrap();
    library
        .definition(type_name, &[], sort_prop, proposition, Hint::Abbrev)
        .unwrap();
    let axiom_name = library.name("Lib.assumption").unwrap();
    let axiom_type = library.constant(type_name, &[]);
    library.axiom(axiom_name, &[], axiom_type).unwrap();

    let lib_parent = library.name("Lib").unwrap();
    let string_three_pif = library.name_str(lib_parent, "3").unwrap();
    let numeric_three_pif = library.name_num(lib_parent, 3).unwrap();
    let true_name = library.name("Bool.true").unwrap();
    let true_term = library.constant(true_name, &[]);
    library
        .definition(string_three_pif, &[], bool_term, true_term, Hint::Abbrev)
        .unwrap();
    let true_name = library.name("Bool.true").unwrap();
    let true_term = library.constant(true_name, &[]);
    library
        .definition(numeric_three_pif, &[], bool_term, true_term, Hint::Abbrev)
        .unwrap();

    let string_three_term = library.constant(string_three_pif, &[]);
    let numeric_three_term = library.constant(numeric_three_pif, &[]);
    let assumption = library.constant(axiom_name, &[]);
    let first_binder = library.name("ignored_string").unwrap();
    let value_with_string = library.let_(first_binder, bool_term, string_three_term, assumption);
    let second_binder = library.name("ignored_numeric").unwrap();
    let hidden_value = library.let_(
        second_binder,
        bool_term,
        numeric_three_term,
        value_with_string,
    );
    let lib_type_name = library.name("Lib.Type").unwrap();
    let lib_type = library.constant(lib_type_name, &[]);
    let hidden_name = library.name("Lib.hidden").unwrap();
    library
        .definition(hidden_name, &[], lib_type, hidden_value, Hint::Abbrev)
        .unwrap();
    let opaque_name = library.name("Lib.opaque").unwrap();
    let hidden = library.constant(hidden_name, &[]);
    library.opaque(opaque_name, &[], lib_type, hidden).unwrap();
    let unused_name = library.name("Lib.unrelated").unwrap();
    let true_name = library.name("Bool.true").unwrap();
    let true_term = library.constant(true_name, &[]);
    library
        .definition(unused_name, &[], bool_term, true_term, Hint::Abbrev)
        .unwrap();

    let library = library.to_text();
    let library_digest = Digest::of(library.as_bytes());
    let library_hex = library_digest.hex();

    let mut proof = Writer::new("native", "closure-proof 0.1")
        .unwrap()
        .ascii_names_only();
    proof.import(&prelude_hex).unwrap();
    proof.import(&library_hex).unwrap();
    let type_name = proof.name("Lib.Type").unwrap();
    let proposition = proof.constant(type_name, &[]);
    let opaque_name = proof.name("Lib.opaque").unwrap();
    let opaque = proof.constant(opaque_name, &[]);
    let helper_name = proof.name("Proof.helper").unwrap();
    proof
        .theorem(helper_name, &[], proposition, opaque)
        .unwrap();
    let proof = proof.to_text();
    let proof_digest = Digest::of(proof.as_bytes());
    let proof_hex = proof_digest.hex();

    let imports = vec![prelude_hex, library_hex, proof_hex];
    let placeholders = vec![Digest::of(b"placeholder").hex(); 3];
    let first_claim = write_claim(&imports, &placeholders);
    let first_claim_digest = Digest::of(first_claim.as_bytes());
    let prefix_entries = [
        ChainEntry {
            role: Role::Prelude,
            digest: prelude_digest,
        },
        ChainEntry {
            role: Role::Library,
            digest: library_digest,
        },
        ChainEntry {
            role: Role::Proof,
            digest: proof_digest,
        },
    ];
    let first_claim_entry = ChainEntry {
        role: Role::Claim,
        digest: first_claim_digest,
    };
    let first_source = MemSource::default();
    let mut first_source = first_source;
    first_source.add(prelude.as_bytes());
    first_source.add(library.as_bytes());
    first_source.add(proof.as_bytes());
    first_source.add(first_claim.as_bytes());
    let mut first_entries = prefix_entries.to_vec();
    first_entries.push(first_claim_entry);
    let first_loaded = load_chain(
        &Resolver::new(&first_source),
        &first_entries,
        &LoadOptions::default(),
    )
    .unwrap();
    let claim_hints = ["Claim.root", "Claim.option_root", "Claim.nat_root"]
        .iter()
        .map(|name| {
            goal_digest(
                &first_loaded.env.store,
                first_loaded.env.get(&Name::from_dotted(name)).unwrap().ty,
            )
            .unwrap()
            .hex()
        })
        .collect::<Vec<_>>();
    let claim = write_claim(&imports, &claim_hints);
    let claim_digest = Digest::of(claim.as_bytes());
    let mut source = MemSource::default();
    source.add(prelude.as_bytes());
    source.add(library.as_bytes());
    source.add(proof.as_bytes());
    source.add(claim.as_bytes());
    let mut entries = prefix_entries.to_vec();
    entries.push(ChainEntry {
        role: Role::Claim,
        digest: claim_digest,
    });
    let loaded = load_chain(&Resolver::new(&source), &entries, &LoadOptions::default()).unwrap();
    let goals = check_goals(&loaded, None, None).unwrap();
    let root = Name::from_dotted("Claim.root");
    let string_three = Name::str(&Name::str(&Name::anonymous(), "Lib"), "3");
    let numeric_three = Name::num(&Name::str(&Name::anonymous(), "Lib"), 3);
    assert_eq!(
        string_three.parts().last(),
        Some(&NamePart::Str("3".to_string()))
    );
    assert_eq!(numeric_three.parts().last(), Some(&NamePart::Num(3)));
    assert!(loaded.env.get(&root).is_some());
    Fixture {
        loaded,
        goals,
        string_three,
        numeric_three,
    }
}

pub(crate) fn goal<'a>(fixture: &'a Fixture, claim_id: &str) -> &'a CheckedGoal {
    fixture
        .goals
        .iter()
        .find(|goal| goal.claim_id == claim_id)
        .unwrap()
}

#[test]
fn fixture_loads_four_roles_three_claims_and_structured_name_keys() {
    let f = fixture();
    let roles = f
        .loaded
        .files
        .iter()
        .map(|file| file.role)
        .collect::<Vec<_>>();
    assert_eq!(
        roles,
        [Role::Prelude, Role::Library, Role::Proof, Role::Claim]
    );
    assert_eq!(f.goals.len(), 3);
    let goals = f
        .goals
        .iter()
        .map(|g| (g.claim_id.as_str(), g.theorem.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        goals,
        [
            ("closure.root", Name::from_dotted("Claim.root")),
            ("closure.option", Name::from_dotted("Claim.option_root")),
            ("closure.nat", Name::from_dotted("Claim.nat_root")),
        ]
    );

    let claim = &f.loaded.files[3];
    assert_eq!(claim.role, Role::Claim);
    assert_eq!(claim.decls.len(), 3);
    assert!(claim.decls.iter().all(|decl| decl.kind == Kind::Theorem));
    assert_eq!(
        goal(&f, "closure.root").theorem,
        Name::from_dotted("Claim.root")
    );
    let helper = Name::from_dotted("Proof.helper");
    assert!(f.loaded.env.get(&helper).is_some());
    assert_ne!(f.string_three, f.numeric_three);
    assert!(f.loaded.env.get(&f.string_three).is_some());
    assert!(f.loaded.env.get(&f.numeric_three).is_some());
}
