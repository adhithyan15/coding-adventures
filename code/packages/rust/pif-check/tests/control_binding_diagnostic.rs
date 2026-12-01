//! ADL-020.3a: the opt-in raw control-binding diagnostic.

mod common;

use common::*;
use pif_check::cli::run;
use pif_check::control::{parse_signoff, parse_signoff_control_binding};
use pif_check::{CheckError, Digest};
use pif_writer::Writer;

struct World {
    t: Tmp,
    store: String,
    prelude: Vec<u8>,
    proof: String,
    claim: String,
    chain: String,
    rules: Vec<u8>,
    goals: String,
    signoff: String,
}

fn world(profile: &str) -> World {
    let t = Tmp::new();
    let prelude = prelude();
    let prelude_digest = Digest::of(&prelude);
    let prelude_hex = prelude_digest.hex();

    let mut proof_writer = Writer::new("native", "diagnostic-proof 0.1")
        .unwrap()
        .ascii_names_only();
    proof_writer.import(&prelude_hex).unwrap();
    let proof = proof_writer.to_text();
    let proof_digest = Digest::of(proof.as_bytes());
    let proof_hex = proof_digest.hex();
    let claim = claim_over_prelude(
        &[prelude_hex.clone(), proof_hex.clone()],
        "gates.and_comm",
        WORKED_DIGEST,
        "Pif.and_comm",
    );
    let claim_digest = Digest::of(claim.as_bytes());
    let chain = format!(
        "pif-chain 1\nprelude sha256:{prelude_hex}\nproof sha256:{proof_hex}\nclaim sha256:{}\n",
        claim_digest.hex()
    );

    // Independently pinned worked-goal CTE, rather than a display derived from the claim bytes.
    let goals = "gates.and_comm Pd(<\"a\">,C<\"Bool\">[],Pd(<\"b\">,C<\"Bool\">[],A(A(A(C<\"Eq\">[s(z)],C<\"Bool\">[]),A(A(C<\"Pif\",\"and\">[],v1),v0)),A(A(C<\"Pif\",\"and\">[],v0),v1))))\n".to_string();

    let rules = format!("pif-rules 2\nbase prelude sha256:{prelude_hex}\n").into_bytes();
    let base_environment = Digest::env_start().fold(&prelude_digest);
    let goals_sha256 = Digest::of(
        format!(
            "gates.and_comm {WORKED_DIGEST} {}\n",
            base_environment.hex()
        )
        .as_bytes(),
    );
    let signoff = format!(
        "pif-signoff 1\nbase prelude sha256:{prelude_hex}\nbase-environment {}\ngoal gates.and_comm {WORKED_DIGEST}\ngoals-sha256 {}\nrules sha256:{}\nprofile {profile}\n",
        base_environment.hex(),
        goals_sha256.hex(),
        Digest::of(&rules).hex()
    );
    let store = t.0.to_string_lossy().into_owned();
    t.store(&prelude);
    t.store(proof.as_bytes());
    t.store(claim.as_bytes());
    World {
        t,
        store,
        prelude,
        proof,
        claim,
        chain,
        rules,
        goals,
        signoff,
    }
}

fn invoke(
    w: &World,
    profile: &str,
    chain: &str,
    signoff: &str,
    rules: &[u8],
    goals: &str,
    extra: &[&str],
) -> pif_check::cli::Outcome {
    let chain_path = w.t.put("chain.txt", chain.as_bytes());
    let signoff_path = w.t.put("signoff.txt", signoff.as_bytes());
    let rules_path = w.t.put("rules.txt", rules);
    let goals_path = w.t.put("goals.txt", goals.as_bytes());
    let mut args = vec![
        "--control-binding-diagnostic".to_string(),
        "--profile".to_string(),
        profile.to_string(),
        "--store".to_string(),
        w.store.clone(),
        "--chain".to_string(),
        chain_path,
        "--signoff".to_string(),
        signoff_path,
        "--rules".to_string(),
        rules_path,
        "--goals".to_string(),
        goals_path,
    ];
    args.extend(extra.iter().map(|x| (*x).to_string()));
    run(&args)
}

fn assert_refused(out: &pif_check::cli::Outcome) {
    assert_ne!(out.code, 0, "{}", out.stdout);
    assert!(
        !out.stdout.contains("control-binding-diagnostic"),
        "partial diagnostic escaped on refusal: {}",
        out.stdout
    );
}

#[test]
fn strict_diagnostic_reuses_the_real_loader_and_goal_checker() {
    let w = world("adl");
    let out = invoke(&w, "adl", &w.chain, &w.signoff, &w.rules, &w.goals, &[]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(out.stderr.is_empty());
    assert!(out.stdout.starts_with(
        "{\"ok\":true,\"kind\":\"control-binding-diagnostic\",\"classification\":\"diagnostic-only\""
    ));
    assert!(out.stdout.contains("\"base_trust\":\"signoff-checked\""));
    assert!(out
        .stdout
        .contains("\"rules_identity\":\"raw-bytes-matched\""));
    assert!(out.stdout.contains("\"rules_semantics\":\"not-evaluated\""));
    assert!(!out.stdout.contains("dependency_closure"));
    assert!(out.stdout.contains("\"role\":\"proof\""));
    assert!(out.stdout.contains("\"role\":\"claim\""));
    assert!(out.stdout.contains(&format!(
        "\"signoff_observation\":\"{}\"",
        Digest::of(w.signoff.as_bytes()).hex()
    )));
    assert!(out.stdout.contains(&format!(
        "\"chain\":\"{}\"",
        Digest::of(w.chain.as_bytes()).hex()
    )));
    assert!(out.stdout.contains(&format!(
        "\"goals\":\"{}\"",
        Digest::of(w.goals.as_bytes()).hex()
    )));
    assert!(out
        .stdout
        .contains(&format!("\"rules\":\"{}\"", Digest::of(&w.rules).hex())));
    assert!(!out.stdout.contains("certificate_id"));
    assert!(!out.stdout.contains("authenticated"));
    assert!(!out.stdout.contains("authorized"));
    assert!(!out.stdout.contains("rungs"));
}

#[test]
fn strict_diagnostic_can_emit_only_a_checked_goal_dependency_closure() {
    let w = world("adl");
    let out = invoke(
        &w,
        "adl",
        &w.chain,
        &w.signoff,
        &w.rules,
        &w.goals,
        &["--dependency-closure", "gates.and_comm"],
    );
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(out.stdout.contains(
        "\"dependency_closure\":{\"scope\":\"dependency-closure-diagnostic\",\"claim\":\"gates.and_comm\""
    ));
    assert!(out.stdout.contains("\"cardinality\":"));
    for kind in [
        "axiom",
        "definition",
        "theorem",
        "opaque",
        "inductive",
        "constructor",
        "recursor",
    ] {
        assert!(out.stdout.contains(&format!("\"{kind}\":")), "{kind}");
    }

    let unknown = invoke(
        &w,
        "adl",
        &w.chain,
        &w.signoff,
        &w.rules,
        &w.goals,
        &["--dependency-closure", "gates.missing"],
    );
    assert_refused(&unknown);
    assert!(!unknown.stdout.contains("dependency_closure"));

    let chain_path = w.t.put("chain.txt", w.chain.as_bytes());
    let legacy = vec![
        "--store".into(),
        w.store.clone(),
        "--chain".into(),
        chain_path,
        "--dependency-closure".into(),
        "gates.and_comm".into(),
    ];
    assert_eq!(run(&legacy).code, 2);
    let duplicate = invoke(
        &w,
        "adl",
        &w.chain,
        &w.signoff,
        &w.rules,
        &w.goals,
        &[
            "--dependency-closure",
            "gates.and_comm",
            "--dependency-closure",
            "gates.and_comm",
        ],
    );
    assert_eq!(duplicate.code, 2);
    assert!(duplicate
        .stderr
        .contains("--dependency-closure given twice"));
    assert!(duplicate.stdout.is_empty());
}

#[test]
fn legacy_parser_does_not_silently_accept_new_control_fields() {
    let w = world("adl");
    assert!(parse_signoff(&w.signoff).is_err());
    let chain_path = w.t.put("legacy-chain.txt", w.chain.as_bytes());
    let signoff_path = w.t.put("legacy-signoff.txt", w.signoff.as_bytes());
    let out = run(&[
        "--store".into(),
        w.store.clone(),
        "--chain".into(),
        chain_path,
        "--signoff".into(),
        signoff_path,
    ]);
    assert_refused(&out);
    assert!(out.stdout.contains("BadControlFile"));
}

#[test]
fn strict_mode_requires_explicit_unique_inputs_and_profile() {
    let w = world("adl");
    let base = [
        "--control-binding-diagnostic",
        "--profile",
        "adl",
        "--store",
        &w.store,
        "--chain",
        "chain",
        "--signoff",
        "signoff",
        "--rules",
        "rules",
        "--goals",
        "goals",
    ];
    for missing_flag in ["--profile", "--signoff", "--rules", "--goals"] {
        let mut args = base.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let index = args.iter().position(|arg| arg == missing_flag).unwrap();
        args.drain(index..=index + 1);
        assert_eq!(run(&args).code, 2, "{missing_flag}");
    }
    let missing_value = base[..base.len() - 1]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    assert_eq!(run(&missing_value).code, 2);

    let mut duplicate_profile = base.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    duplicate_profile.extend(["--profile".into(), "plain".into()]);
    assert_eq!(run(&duplicate_profile).code, 2);

    let mut duplicate_diagnostic = base.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    duplicate_diagnostic.push("--control-binding-diagnostic".into());
    assert_eq!(run(&duplicate_diagnostic).code, 2);
    let mut invalid_profile = base.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let profile_index = invalid_profile.iter().position(|arg| arg == "adl").unwrap();
    invalid_profile[profile_index] = "unsupported".into();
    assert_eq!(run(&invalid_profile).code, 2);

    for forbidden in ["--authenticated", "--principal"] {
        let mut args = base.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        args.extend([forbidden.into(), "caller-value".into()]);
        assert_eq!(run(&args).code, 2, "{forbidden}");
    }

    for forbidden in ["--allow", "--unsafe-no-allow", "--allow-no-claim"] {
        let mut args = base.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        if forbidden == "--allow" {
            args.extend([forbidden.into(), "allow".into()]);
        } else {
            args.push(forbidden.into());
        }
        assert_eq!(run(&args).code, 2, "{forbidden}");
    }
    for unbound_policy in ["--registry", "--withdrawn-logic"] {
        let mut args = base.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let first_value = if unbound_policy == "--registry" {
            "registry-file"
        } else {
            "1"
        };
        let second_value = if unbound_policy == "--registry" {
            "second-registry-file"
        } else {
            "2"
        };
        args.extend([unbound_policy.into(), first_value.into()]);
        assert_eq!(run(&args).code, 2, "{unbound_policy}");
        args.extend([unbound_policy.into(), second_value.into()]);
        assert_eq!(run(&args).code, 2, "repeated {unbound_policy}");
    }

    let not_strict = base[1..].iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(run(&not_strict).code, 2);
}

#[test]
fn strict_mode_requires_exact_rules_header_and_raw_digest() {
    let w = world("adl");
    for bad in [
        b"pif-rules 1\n".as_slice(),
        b"pif-rules 20\n",
        b"pif-rules 2 extra\n",
        b"pif-rules 2\r\n",
        b"pif-rules 2",
    ] {
        // Pin each malformed header's actual digest so this test fails only if the exact
        // header validation is removed, not because the sign-off has a stale rules hash.
        let rebound = w.signoff.replace(
            &format!("rules sha256:{}", Digest::of(&w.rules).hex()),
            &format!("rules sha256:{}", Digest::of(bad).hex()),
        );
        let out = invoke(&w, "adl", &w.chain, &rebound, bad, &w.goals, &[]);
        assert_refused(&out);
    }
    let altered_rules = b"pif-rules 2\nbase adl sha256:0000000000000000000000000000000000000000000000000000000000000000\n";
    let out = invoke(
        &w,
        "adl",
        &w.chain,
        &w.signoff,
        altered_rules,
        &w.goals,
        &[],
    );
    assert_refused(&out);
}

#[test]
fn strict_goal_display_is_compared_even_when_the_claim_id_matches() {
    let w = world("adl");
    let different_display = w.goals.replace(
        "A(A(C<\"Pif\",\"and\">[],v1),v0)",
        "A(A(C<\"Pif\",\"and\">[],v0),v0)",
    );
    let out = invoke(
        &w,
        "adl",
        &w.chain,
        &w.signoff,
        &w.rules,
        &different_display,
        &[],
    );
    assert_eq!(out.code, 1, "{}", out.stdout);
    assert!(out.stdout.contains("\"error\":\"DisplayBindingMismatch\""));
}

#[test]
fn strict_signoff_goal_count_is_capped_and_duplicate_ids_are_linear_checked() {
    let digest = Digest::of(b"goal").hex();
    let prefix = format!(
        "pif-signoff 1\nbase-environment {}\n",
        Digest::of(b"base").hex()
    );
    let suffix = format!("goals-sha256 {digest}\nrules sha256:{digest}\nprofile adl\n");
    let build = |count: usize| {
        let mut text = prefix.clone();
        for i in 0..count {
            text.push_str(&format!("goal c{i} {digest}\n"));
        }
        text.push_str(&suffix);
        text
    };

    let exact = build(pif_check::goals::MAX_GOAL_LINES);
    assert!(parse_signoff_control_binding(&exact).is_ok());
    let over = build(pif_check::goals::MAX_GOAL_LINES + 1);
    assert!(matches!(
        parse_signoff_control_binding(&over),
        Err(CheckError::BadControlFile {
            what: "sign-off",
            why: "too many goal lines",
            ..
        })
    ));

    for repeated_digest in [digest.clone(), Digest::of(b"different goal").hex()] {
        let duplicate =
            format!("{prefix}goal same-id {digest}\ngoal same-id {repeated_digest}\n{suffix}");
        assert!(matches!(
            parse_signoff_control_binding(&duplicate),
            Err(CheckError::BadControlFile {
                what: "sign-off",
                why: "duplicate goal id",
                ..
            })
        ));
    }
}

#[test]
fn profile_selection_must_match_the_signoff_in_both_directions() {
    let adl = world("adl");
    assert_refused(&invoke(
        &adl,
        "plain",
        &adl.chain,
        &adl.signoff,
        &adl.rules,
        &adl.goals,
        &[],
    ));
    let plain = world("plain");
    let plain_result = invoke(
        &plain,
        "plain",
        &plain.chain,
        &plain.signoff,
        &plain.rules,
        &plain.goals,
        &[],
    );
    assert_eq!(plain_result.code, 0, "{}", plain_result.stdout);
    assert!(plain_result
        .stdout
        .contains("\"classification\":\"diagnostic-only\""));
    assert!(!plain_result.stdout.contains("eligible"));
    assert_refused(&invoke(
        &plain,
        "adl",
        &plain.chain,
        &plain.signoff,
        &plain.rules,
        &plain.goals,
        &[],
    ));
}

#[test]
fn strict_mode_rejects_missing_duplicate_unknown_and_invalid_signoff_controls() {
    let w = world("adl");
    let cases = [
        w.signoff.replace("rules sha256:", "missing-rules sha256:"),
        w.signoff.replace("rules sha256:", "rules sha256:sha256:"),
        w.signoff.replace("profile adl\n", ""),
        w.signoff.replace("profile adl\n", "profile adl\nprofile plain\n"),
        w.signoff.replace("rules sha256:", "rules sha256:0000000000000000000000000000000000000000000000000000000000000000\nrules sha256:"),
        w.signoff.replace("profile adl\n", "profile bogus\n"),
        format!("{}unexpected value\n", w.signoff),
    ];
    for signoff in cases {
        assert_refused(&invoke(
            &w,
            "adl",
            &w.chain,
            &signoff,
            &w.rules,
            &w.goals,
            &[],
        ));
    }
}

#[test]
fn strict_mode_rejects_suffix_only_chain_and_same_digest_different_base_role() {
    let w = world("adl");
    let claim_digest = Digest::of(w.claim.as_bytes()).hex();
    let suffix_only = format!(
        "pif-chain 1\nproof sha256:{}\nclaim sha256:{claim_digest}\n",
        Digest::of(w.proof.as_bytes()).hex()
    );
    assert_refused(&invoke(
        &w,
        "adl",
        &suffix_only,
        &w.signoff,
        &w.rules,
        &w.goals,
        &[],
    ));

    let base_digest = Digest::of(&w.prelude).hex();
    let wrong_role_signoff = w.signoff.replace(
        &format!("base prelude sha256:{base_digest}"),
        &format!("base library sha256:{base_digest}"),
    );
    assert_refused(&invoke(
        &w,
        "adl",
        &w.chain,
        &wrong_role_signoff,
        &w.rules,
        &w.goals,
        &[],
    ));
}

#[test]
fn strict_mode_checks_base_fold_actual_goal_types_and_aggregate() {
    let w = world("adl");
    let changed_base = w.signoff.replace(
        &format!(
            "base-environment {}",
            Digest::env_start().fold(&Digest::of(&w.prelude)).hex()
        ),
        &format!("base-environment {}", Digest::of(b"changed-base").hex()),
    );
    assert_refused(&invoke(
        &w,
        "adl",
        &w.chain,
        &changed_base,
        &w.rules,
        &w.goals,
        &[],
    ));

    let changed_goal = w
        .signoff
        .replace(WORKED_DIGEST, &Digest::of(b"changed-goal").hex());
    assert_refused(&invoke(
        &w,
        "adl",
        &w.chain,
        &changed_goal,
        &w.rules,
        &w.goals,
        &[],
    ));

    let changed_aggregate = w.signoff.replace(
        &format!("goals-sha256 {}", {
            let base = Digest::env_start().fold(&Digest::of(&w.prelude));
            Digest::of(format!("gates.and_comm {WORKED_DIGEST} {}\n", base.hex()).as_bytes()).hex()
        }),
        &format!("goals-sha256 {}", Digest::of(b"changed-aggregate").hex()),
    );
    assert_refused(&invoke(
        &w,
        "adl",
        &w.chain,
        &changed_aggregate,
        &w.rules,
        &w.goals,
        &[],
    ));

    let changed_goals = w.goals.replace("gates.and_comm ", "gates.other_claim ");
    assert_refused(&invoke(
        &w,
        "adl",
        &w.chain,
        &w.signoff,
        &w.rules,
        &changed_goals,
        &[],
    ));
}
