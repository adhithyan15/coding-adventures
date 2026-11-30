//! PIF-003e.2: load the ordered unsigned proof side and retain the signed-base boundary.

mod common;

use common::*;
use lean_kernel::pif::PifError;
use pif_check::chain::{load_chain, LoadOptions};
use pif_check::control::{ChainEntry, Role};
use pif_check::cte::goal_digest;
use pif_check::goals::{aggregate, check_goals, CheckedGoal};
use pif_check::registry::{Entry, Registry};
use pif_check::resolver::Resolver;
use pif_check::{CheckError, Digest};
use pif_writer::{Level, Writer};

fn proof_file(imports: &[String], name: &str, proof_name: Option<&str>) -> String {
    let mut w = Writer::new("native", "proof 0.1").unwrap();
    for import in imports {
        w.import(import).unwrap();
    }
    let bool_n = w.name("Bool").unwrap();
    let true_n = w.name("Bool.true").unwrap();
    let eq_n = w.name("Eq").unwrap();
    let refl_n = w.name("Eq.refl").unwrap();
    let (bool_c, true_c) = (w.constant(bool_n, &[]), w.constant(true_n, &[]));
    let level = w.level_succ(Level::ZERO);
    let eq = w.constant(eq_n, &[level]);
    let refl = w.constant(refl_n, &[level]);
    let ty = w.app_many(eq, &[bool_c, true_c, true_c]);
    let value = if let Some(proof_name) = proof_name {
        let n = w.name(proof_name).unwrap();
        w.constant(n, &[])
    } else {
        w.app_many(refl, &[bool_c, true_c])
    };
    let theorem = w.name(name).unwrap();
    w.theorem(theorem, &[], ty, value).unwrap();
    w.to_text()
}

fn claim_file(imports: &[String], theorem_name: &str, proof_name: &str) -> String {
    let mut w = Writer::new("native", "claim 0.1")
        .unwrap()
        .ascii_names_only();
    for import in imports {
        w.import(import).unwrap();
    }
    let bool_n = w.name("Bool").unwrap();
    let true_n = w.name("Bool.true").unwrap();
    let eq_n = w.name("Eq").unwrap();
    let (bool_c, true_c) = (w.constant(bool_n, &[]), w.constant(true_n, &[]));
    let level = w.level_succ(Level::ZERO);
    let eq = w.constant(eq_n, &[level]);
    let ty = w.app_many(eq, &[bool_c, true_c, true_c]);
    let proof = w.name(proof_name).unwrap();
    let proof = w.constant(proof, &[]);
    let theorem = w.name(theorem_name).unwrap();
    w.theorem(theorem, &[], ty, proof).unwrap();
    w.goal("proof.claim", theorem, &simple_goal_digest().hex())
        .unwrap();
    w.to_text()
}

fn simple_goal_digest() -> Digest {
    let mut env = lean_kernel::Environment::new();
    let bool_ty = env
        .store
        .constant(&lean_kernel::Name::from_dotted("Bool"), &[]);
    let true_val = env
        .store
        .constant(&lean_kernel::Name::from_dotted("Bool.true"), &[]);
    let level = lean_kernel::Level::succ(&lean_kernel::Level::zero());
    let eq = env
        .store
        .constant(&lean_kernel::Name::from_dotted("Eq"), &[level]);
    let ty = env.store.apps(eq, &[bool_ty, true_val, true_val]);
    goal_digest(&env.store, ty).unwrap()
}

fn cli_args(tmp: &Tmp, chain: &str, signoff: &str) -> Vec<String> {
    vec![
        "--store".into(),
        tmp.0.to_string_lossy().into_owned(),
        "--chain".into(),
        chain.into(),
        "--signoff".into(),
        signoff.into(),
    ]
}

fn suffix_chain(files: &[ChainEntry]) -> String {
    let mut out = String::from("pif-chain 1\n");
    for file in files {
        out.push_str(&format!(
            "{} sha256:{}\n",
            file.role.word(),
            file.digest.hex()
        ));
    }
    out
}

fn signoff_for(goal_id: &str, goal_digest: Digest, base_file: Digest, base_env: Digest) -> String {
    let goals = [CheckedGoal {
        claim_id: goal_id.into(),
        theorem: lean_kernel::Name::from_dotted("Pif.proof_claim"),
        digest: goal_digest,
        listed: false,
    }];
    let aggregate = aggregate(&goals, &base_env);
    format!(
        "pif-signoff 1\nbase prelude sha256:{}\nbase-environment {}\ngoal {} {}\ngoals-sha256 {}\n",
        base_file.hex(),
        base_env.hex(),
        goal_id,
        goals[0].digest.hex(),
        aggregate.hex()
    )
}

fn json_string_field(json: &str, name: &str) -> String {
    let prefix = format!("\"{name}\":\"");
    json.split_once(&prefix)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_string()
}

#[test]
fn cli_loads_suffix_only_signoffs_reports_proof_digests_and_rejects_goal_injection() {
    let tmp = Tmp::new();
    let p = prelude();
    let p_digest = tmp.store(&p);
    let p_hex = p_digest.hex();
    let first = proof_file(std::slice::from_ref(&p_hex), "Λ.lemma", None);
    let first_digest = tmp.store(first.as_bytes());
    let first_hex = first_digest.hex();
    let second = proof_file(
        &[p_hex.clone(), first_hex.clone()],
        "Helper.final",
        Some("Λ.lemma"),
    );
    let second_digest = tmp.store(second.as_bytes());
    let second_hex = second_digest.hex();
    let claim = claim_file(
        &[p_hex.clone(), first_hex.clone(), second_hex.clone()],
        "Pif.proof_claim",
        "Helper.final",
    );
    let claim_digest = tmp.store(claim.as_bytes());
    let files = [
        ChainEntry {
            role: Role::Proof,
            digest: first_digest,
        },
        ChainEntry {
            role: Role::Proof,
            digest: second_digest,
        },
        ChainEntry {
            role: Role::Claim,
            digest: claim_digest,
        },
    ];
    let chain_path = tmp.put("chain.txt", suffix_chain(&files).as_bytes());
    let base_env = Digest::env_start().fold(&p_digest);
    let signoff_text = signoff_for("proof.claim", simple_goal_digest(), p_digest, base_env);
    let signoff_path = tmp.put("signoff.txt", signoff_text.as_bytes());
    let args = cli_args(&tmp, &chain_path, &signoff_path);
    let outcome = pif_check::cli::run(&args);
    assert_eq!(outcome.code, 0, "{}", outcome.stdout);
    assert!(outcome
        .stdout
        .contains(&format!("\"base_environment\":\"{}\"", base_env.hex())));
    assert!(outcome.stdout.contains(&format!(
        "\"goals_sha256\":\"{}\"",
        aggregate(
            &[CheckedGoal {
                claim_id: "proof.claim".into(),
                theorem: lean_kernel::Name::from_dotted("Pif.proof_claim"),
                digest: simple_goal_digest(),
                listed: false
            }],
            &base_env
        )
        .hex()
    )));
    let first_row = format!("\"role\":\"proof\",\"digest\":\"{}\"", first_digest.hex());
    let second_row = format!("\"role\":\"proof\",\"digest\":\"{}\"", second_digest.hex());
    assert!(outcome.stdout.find(&first_row).unwrap() < outcome.stdout.find(&second_row).unwrap());

    // A different proof suffix preserves the signed base and goal aggregate, while its full
    // environment digest changes. Sign-off verification is therefore bound to the base fold.
    let changed_second = proof_file(
        &[p_hex.clone(), first_hex.clone()],
        "Helper.revised",
        Some("Λ.lemma"),
    );
    let changed_second_digest = tmp.store(changed_second.as_bytes());
    let changed_claim = claim_file(
        &[p_hex, first_hex, changed_second_digest.hex()],
        "Pif.proof_claim",
        "Helper.revised",
    );
    let changed_claim_digest = tmp.store(changed_claim.as_bytes());
    let changed_files = [
        files[0],
        ChainEntry {
            role: Role::Proof,
            digest: changed_second_digest,
        },
        ChainEntry {
            role: Role::Claim,
            digest: changed_claim_digest,
        },
    ];
    let changed_chain_path = tmp.put("changed-chain.txt", suffix_chain(&changed_files).as_bytes());
    let changed_outcome = pif_check::cli::run(&cli_args(&tmp, &changed_chain_path, &signoff_path));
    assert_eq!(changed_outcome.code, 0, "{}", changed_outcome.stdout);
    assert!(changed_outcome
        .stdout
        .contains(&format!("\"base_environment\":\"{}\"", base_env.hex())));
    let aggregate_field = format!(
        "\"goals_sha256\":\"{}\"",
        aggregate(
            &[CheckedGoal {
                claim_id: "proof.claim".into(),
                theorem: lean_kernel::Name::from_dotted("Pif.proof_claim"),
                digest: simple_goal_digest(),
                listed: false
            }],
            &base_env
        )
        .hex()
    );
    assert!(changed_outcome.stdout.contains(&aggregate_field));
    assert_eq!(
        json_string_field(&outcome.stdout, "base_environment"),
        json_string_field(&changed_outcome.stdout, "base_environment")
    );
    assert_eq!(
        json_string_field(&outcome.stdout, "goals_sha256"),
        json_string_field(&changed_outcome.stdout, "goals_sha256")
    );
    assert_ne!(
        json_string_field(&outcome.stdout, "environment"),
        json_string_field(&changed_outcome.stdout, "environment")
    );
    assert!(changed_outcome
        .stdout
        .contains(&changed_second_digest.hex()));

    let (p, first, second, injected_claim) = goal_injection_files();
    let p_digest = tmp.store(&p);
    let first_digest = tmp.store(first.as_bytes());
    let second_digest = tmp.store(second.as_bytes());
    let injected_digest = tmp.store(injected_claim.as_bytes());
    let injected_files = [
        ChainEntry {
            role: Role::Proof,
            digest: first_digest,
        },
        ChainEntry {
            role: Role::Proof,
            digest: second_digest,
        },
        ChainEntry {
            role: Role::Claim,
            digest: injected_digest,
        },
    ];
    let injected_chain_path = tmp.put(
        "injected-chain.txt",
        suffix_chain(&injected_files).as_bytes(),
    );
    let injected_base = Digest::env_start().fold(&p_digest);
    let injected_signoff = signoff_for("proof.mine", mine_goal_digest(), p_digest, injected_base);
    let injected_signoff_path = tmp.put("injected-signoff.txt", injected_signoff.as_bytes());
    let injected_outcome = pif_check::cli::run(&cli_args(
        &tmp,
        &injected_chain_path,
        &injected_signoff_path,
    ));
    assert_eq!(injected_outcome.code, 1, "{}", injected_outcome.stdout);
    assert!(injected_outcome
        .stdout
        .contains("\"error\":\"GoalConstantRedeclared\""));
}

#[test]
fn two_proof_files_fold_in_order_and_allow_a_unicode_helper_used_only_in_the_claim_body() {
    let p = prelude();
    let p_hex = Digest::of(&p).hex();
    let first = proof_file(std::slice::from_ref(&p_hex), "Λ.lemma", None);
    let first_hex = Digest::of(first.as_bytes()).hex();
    let second = proof_file(
        &[p_hex.clone(), first_hex.clone()],
        "Helper.final",
        Some("Λ.lemma"),
    );
    let second_hex = Digest::of(second.as_bytes()).hex();
    let claim = claim_file(
        &[p_hex, first_hex, second_hex],
        "Pif.proof_claim",
        "Helper.final",
    );
    let chain = [
        entry(Role::Prelude, &p),
        entry(Role::Proof, first.as_bytes()),
        entry(Role::Proof, second.as_bytes()),
        entry(Role::Claim, claim.as_bytes()),
    ];
    let source = mem(&[&p, first.as_bytes(), second.as_bytes(), claim.as_bytes()]);
    let loaded = load_chain(&Resolver::new(&source), &chain, &LoadOptions::default()).unwrap();

    assert!(loaded
        .env
        .contains(&lean_kernel::Name::from_dotted("Λ.lemma")));
    assert_eq!(loaded.files[1].prefix, loaded.base_environment);
    assert_eq!(
        loaded.files[2].prefix,
        loaded.base_environment.fold(&Digest::of(first.as_bytes()))
    );
    assert_eq!(
        loaded.base_environment,
        Digest::env_start().fold(&Digest::of(&p))
    );
    assert_eq!(
        loaded.environment,
        loaded
            .base_environment
            .fold(&Digest::of(first.as_bytes()))
            .fold(&Digest::of(second.as_bytes()))
            .fold(&Digest::of(claim.as_bytes()))
    );
    assert_eq!(check_goals(&loaded, None, None).unwrap().len(), 1);
    let report = pif_check::report::success_report(
        &loaded,
        &pif_check::report::Provided {
            allow_list: false,
            signoff: false,
            goals_list: false,
            registry: false,
            base_trust: "unvetted",
        },
        &[],
        &Digest::of(b"aggregate"),
    )
    .render();
    for digest in [
        Digest::of(first.as_bytes()),
        Digest::of(second.as_bytes()),
        Digest::of(claim.as_bytes()),
    ] {
        assert!(report.contains(&digest.hex()));
    }
    assert!(report.contains("\"role\":\"proof\""));
    let unsigned_bytes = (first.len() + second.len() + claim.len()) as u64;
    let exact_budget = LoadOptions {
        max_unsigned_chain_bytes: Some(unsigned_bytes),
        ..LoadOptions::default()
    };
    assert!(load_chain(&Resolver::new(&source), &chain, &exact_budget).is_ok());
    let short_budget = LoadOptions {
        max_unsigned_chain_bytes: Some(unsigned_bytes - 1),
        ..LoadOptions::default()
    };
    assert_eq!(
        load_chain(&Resolver::new(&source), &chain, &short_budget)
            .err()
            .unwrap(),
        CheckError::UnsignedChainBytesExceeded {
            index: 3,
            role: "claim",
            attempted: u128::from(unsigned_bytes),
            limit: unsigned_bytes - 1,
        }
    );
}

#[test]
fn reordered_or_skipped_proof_imports_are_refused() {
    let p = prelude();
    let p_hex = Digest::of(&p).hex();
    let first = proof_file(std::slice::from_ref(&p_hex), "Helper.first", None);
    let first_hex = Digest::of(first.as_bytes()).hex();
    let second = proof_file(&[first_hex], "Helper.second", Some("Helper.first"));
    let chain = [
        entry(Role::Prelude, &p),
        entry(Role::Proof, first.as_bytes()),
        entry(Role::Proof, second.as_bytes()),
    ];
    let source = mem(&[&p, first.as_bytes(), second.as_bytes()]);
    assert_eq!(
        load_chain(&Resolver::new(&source), &chain, &LoadOptions::default())
            .err()
            .unwrap(),
        CheckError::Read {
            index: 2,
            role: "proof",
            error: PifError::ImportMismatch
        }
    );
}

#[test]
fn proof_side_axioms_are_refused_by_the_loader() {
    let p = prelude();
    let mut w = Writer::new("native", "proof 0.1").unwrap();
    w.import(&Digest::of(&p).hex()).unwrap();
    let false_n = w.name("False").unwrap();
    let false_c = w.constant(false_n, &[]);
    let axiom = w.name("Proof.assumption").unwrap();
    w.axiom(axiom, &[], false_c).unwrap();
    let proof = w.to_text();
    let chain = [
        entry(Role::Prelude, &p),
        entry(Role::Proof, proof.as_bytes()),
    ];
    let source = mem(&[&p, proof.as_bytes()]);
    assert_eq!(
        load_chain(&Resolver::new(&source), &chain, &LoadOptions::default())
            .err()
            .unwrap(),
        CheckError::Read {
            index: 1,
            role: "proof",
            error: PifError::AxiomNotAllowed
        }
    );
}

fn mine_goal_digest() -> Digest {
    let mut env = lean_kernel::Environment::new();
    let bool_ty = env
        .store
        .constant(&lean_kernel::Name::from_dotted("Bool"), &[]);
    let mine = env
        .store
        .constant(&lean_kernel::Name::from_dotted("Pif.mine"), &[]);
    let eq_level = lean_kernel::Level::succ(&lean_kernel::Level::zero());
    let eq = env
        .store
        .constant(&lean_kernel::Name::from_dotted("Eq"), &[eq_level]);
    let ty = env.store.apps(eq, &[bool_ty, mine, mine]);
    goal_digest(&env.store, ty).unwrap()
}

fn goal_injection_files() -> (Vec<u8>, String, String, String) {
    let p = prelude();
    let mut w = Writer::new("native", "proof 0.1").unwrap();
    w.import(&Digest::of(&p).hex()).unwrap();
    let bool_n = w.name("Bool").unwrap();
    let true_n = w.name("Bool.true").unwrap();
    let mine_n = w.name("Pif.mine").unwrap();
    let bool_c = w.constant(bool_n, &[]);
    let true_c = w.constant(true_n, &[]);
    w.definition(mine_n, &[], bool_c, true_c, pif_writer::Hint::Regular(1))
        .unwrap();
    let first = w.to_text();
    let p_hex = Digest::of(&p).hex();
    let first_hex = Digest::of(first.as_bytes()).hex();
    let second = proof_file(&[p_hex.clone(), first_hex.clone()], "Helper.second", None);
    let second_hex = Digest::of(second.as_bytes()).hex();

    let mut w = Writer::new("native", "claim 0.1")
        .unwrap()
        .ascii_names_only();
    for import in [&p_hex, &first_hex, &second_hex] {
        w.import(import).unwrap();
    }
    let bool_n = w.name("Bool").unwrap();
    let mine_n = w.name("Pif.mine").unwrap();
    let eq_n = w.name("Eq").unwrap();
    let refl_n = w.name("Eq.refl").unwrap();
    let bool_c = w.constant(bool_n, &[]);
    let mine_c = w.constant(mine_n, &[]);
    let level = w.level_succ(Level::ZERO);
    let eq = w.constant(eq_n, &[level]);
    let refl = w.constant(refl_n, &[level]);
    let ty = w.app_many(eq, &[bool_c, mine_c, mine_c]);
    let proof = w.app_many(refl, &[bool_c, mine_c]);
    let theorem = w.name("Pif.mine_goal").unwrap();
    w.theorem(theorem, &[], ty, proof).unwrap();
    w.goal("proof.mine", theorem, &mine_goal_digest().hex())
        .unwrap();
    let claim = w.to_text();
    (p, first, second, claim)
}

#[test]
fn actual_goal_constants_reject_redeclarations_in_the_first_proof_even_without_a_goals_list() {
    let (p, first, second, claim) = goal_injection_files();
    let chain = [
        entry(Role::Prelude, &p),
        entry(Role::Proof, first.as_bytes()),
        entry(Role::Proof, second.as_bytes()),
        entry(Role::Claim, claim.as_bytes()),
    ];
    let source = mem(&[&p, first.as_bytes(), second.as_bytes(), claim.as_bytes()]);

    assert_eq!(
        load_chain(&Resolver::new(&source), &chain, &LoadOptions::default())
            .err()
            .unwrap(),
        CheckError::GoalConstantRedeclared("Pif.mine".into())
    );
    // A supplied but incomplete list is only an early hint; it cannot disable the post-read check.
    let options = LoadOptions {
        goal_constants: std::collections::HashSet::from([lean_kernel::Name::from_dotted("Bool")]),
        ..LoadOptions::default()
    };
    assert_eq!(
        load_chain(&Resolver::new(&source), &chain, &options)
            .err()
            .unwrap(),
        CheckError::GoalConstantRedeclared("Pif.mine".into())
    );
    let complete_hint = LoadOptions {
        goal_constants: std::collections::HashSet::from([lean_kernel::Name::from_dotted(
            "Pif.mine",
        )]),
        ..LoadOptions::default()
    };
    assert_eq!(
        load_chain(&Resolver::new(&source), &chain, &complete_hint)
            .err()
            .unwrap(),
        CheckError::Read {
            index: 1,
            role: "proof",
            error: PifError::GoalConstantRedeclared,
        }
    );
}

fn axiom_claim(imports: &[String]) -> String {
    let mut w = Writer::new("native", "claim 0.1")
        .unwrap()
        .ascii_names_only();
    for import in imports {
        w.import(import).unwrap();
    }
    let false_n = w.name("False").unwrap();
    let false_c = w.constant(false_n, &[]);
    let axiom = w.name("Warrant.Assume.proof_prefix").unwrap();
    w.axiom(axiom, &[], false_c).unwrap();
    w.to_text()
}

#[test]
fn claim_registry_uses_the_exact_full_prefix_and_proof_axioms_are_always_refused() {
    let p = prelude();
    let p_hex = Digest::of(&p).hex();
    let proof = proof_file(std::slice::from_ref(&p_hex), "Helper.proof", None);
    let proof_hex = Digest::of(proof.as_bytes()).hex();
    let imports = [p_hex.clone(), proof_hex.clone()];
    let claim = axiom_claim(&imports);
    let chain = [
        entry(Role::Prelude, &p),
        entry(Role::Proof, proof.as_bytes()),
        entry(Role::Claim, claim.as_bytes()),
    ];
    let source = mem(&[&p, proof.as_bytes(), claim.as_bytes()]);
    let base_prefix = Digest::env_start().fold(&Digest::of(&p));
    let full_prefix = base_prefix.fold(&Digest::of(proof.as_bytes()));
    let registry_for = |prefix| {
        let mut registry = Registry::default();
        let mut env = lean_kernel::Environment::new();
        let false_ty = env
            .store
            .constant(&lean_kernel::Name::from_dotted("False"), &[]);
        registry.add(Entry {
            name: lean_kernel::Name::from_dotted("Warrant.Assume.proof_prefix"),
            params: vec![],
            type_digest: goal_digest(&env.store, false_ty).unwrap(),
            prefix,
        });
        registry
    };
    let base_registry = registry_for(base_prefix);
    let options = LoadOptions {
        registry: Some(&base_registry),
        ..LoadOptions::default()
    };
    assert_eq!(
        load_chain(&Resolver::new(&source), &chain, &options)
            .err()
            .unwrap(),
        CheckError::Read {
            index: 2,
            role: "claim",
            error: PifError::AxiomNotAllowed
        }
    );
    let exact_registry = registry_for(full_prefix);
    let options = LoadOptions {
        registry: Some(&exact_registry),
        ..LoadOptions::default()
    };
    assert!(load_chain(&Resolver::new(&source), &chain, &options).is_ok());

    let changed_proof = proof_file(std::slice::from_ref(&p_hex), "Helper.changed", None);
    let changed_hex = Digest::of(changed_proof.as_bytes()).hex();
    let changed_claim = axiom_claim(&[p_hex.clone(), changed_hex]);
    let changed_chain = [
        entry(Role::Prelude, &p),
        entry(Role::Proof, changed_proof.as_bytes()),
        entry(Role::Claim, changed_claim.as_bytes()),
    ];
    let changed_source = mem(&[&p, changed_proof.as_bytes(), changed_claim.as_bytes()]);
    assert_eq!(
        load_chain(&Resolver::new(&changed_source), &changed_chain, &options)
            .err()
            .unwrap(),
        CheckError::Read {
            index: 2,
            role: "claim",
            error: PifError::AxiomNotAllowed
        }
    );

    let mut proof_axiom = Writer::new("native", "proof 0.1").unwrap();
    proof_axiom.import(&p_hex).unwrap();
    let false_n = proof_axiom.name("False").unwrap();
    let false_c = proof_axiom.constant(false_n, &[]);
    let axiom = proof_axiom.name("Warrant.Assume.proof_prefix").unwrap();
    proof_axiom.axiom(axiom, &[], false_c).unwrap();
    let proof_axiom = proof_axiom.to_text();
    let proof_axiom_hex = Digest::of(proof_axiom.as_bytes()).hex();
    let claim = axiom_claim(&[p_hex, proof_axiom_hex]);
    let proof_axiom_chain = [
        entry(Role::Prelude, &p),
        entry(Role::Proof, proof_axiom.as_bytes()),
        entry(Role::Claim, claim.as_bytes()),
    ];
    let proof_axiom_source = mem(&[&p, proof_axiom.as_bytes(), claim.as_bytes()]);
    let registry = registry_for(base_prefix);
    let options = LoadOptions {
        registry: Some(&registry),
        ..LoadOptions::default()
    };
    assert_eq!(
        load_chain(
            &Resolver::new(&proof_axiom_source),
            &proof_axiom_chain,
            &options
        )
        .err()
        .unwrap(),
        CheckError::Read {
            index: 1,
            role: "proof",
            error: PifError::AxiomNotAllowed
        }
    );
}
