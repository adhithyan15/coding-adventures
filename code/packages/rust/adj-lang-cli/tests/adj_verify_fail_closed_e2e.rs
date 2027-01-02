//! `adj-verify` fails closed (ADJ-REASON-MATH §E.5.1).
//!
//! Each test is one probe that used to report `"verified":true` with exit 0
//! although nothing, or only part of the program, had been re-checked.

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use std::process::Command;

/// Write `src` to a scratch directory, run `adj-verify` on it, and return
/// `(exit code, stdout)`.
fn verify(tag: &str, src: &str) -> (i32, String) {
    let dir = scratch(tag);
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .arg(&program)
        .output()
        .expect("run adj-verify");
    (
        out.status.code().expect("adj-verify exited"),
        String::from_utf8(out.stdout).unwrap(),
    )
}

fn assert_rejected(code: i32, out: &str, reason: &str) {
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("{\"verified\":false,"), "{out}");
    assert!(out.contains("\"fully_verified\":false"), "{out}");
    assert!(out.contains(&format!("\"reason\":\"{reason}\"")), "{out}");
}

#[test]
fn an_empty_program_verifies_nothing() {
    let (code, out) = verify("fc_empty", "");
    assert_rejected(code, &out, "nothing_checked");
}

#[test]
fn a_typo_query_verifies_nothing() {
    let (code, out) = verify("fc_typo", "prior 0.2 for influenza\n? flu\n");
    assert_rejected(code, &out, "nothing_checked");
}

#[test]
fn constraints_are_listed_as_unchecked() {
    // Unsatisfiable, and `adj-verify` never calls the solver.
    let (code, out) = verify(
        "fc_constraints",
        "symbol x : scalar\nconstrain x > 3\nconstrain x < 1\ncheck\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"unchecked\":[\"constraints\"]"), "{out}");
}

#[test]
fn constraints_beside_checked_steps_still_fail() {
    let (code, out) = verify(
        "fc_constraints_mixed",
        "prior 0.2 for flu\n? flu\nsymbol x : scalar\nconstrain x > 3\ncheck\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
}

#[test]
fn a_state_machine_is_listed_as_unchecked() {
    let (code, out) = verify(
        "fc_statemachine",
        "statemachine spin {\n    initial a\n    state a { transition on true to b }\n    \
         state b { transition on true to a }\n    exit when done yield ok\n    budget 8 steps\n    \
         source \"loop (worked example)\"\n    trust inferred\n}\nprior 0.2 for flu\n? flu\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(
        out.contains("\"unchecked\":[\"state_machine:spin\"]"),
        "{out}"
    );
}

#[test]
fn computed_table_lookups_are_listed_as_unchecked() {
    let table = "table calibration {\n    columns input, output\n    row (0, 0)\n    \
                 row (10, 100)\n    source \"A worked calibration table.\"\n    \
                 locator \"https://example.test/calibration\"\n    trust consensus\n}\n\
                 ? calibration($i, $o)\n";
    for mode in ["range", "interpolated", "nearest"] {
        let (code, out) = verify(
            &format!("fc_lookup_{mode}"),
            &format!("{table}? lookup calibration input = 5 mode {mode} give output\n"),
        );
        assert_rejected(code, &out, "unchecked_constructs");
        assert!(
            out.contains(&format!("\"unchecked\":[\"lookup:{mode}:calibration\"]")),
            "{out}"
        );
    }
}

const PRECEDENCE: &str = "functional timing(decision)\n\
    relate stable_routine_pending(yes)\n\
    rule { head: timing(await_culture) when: stable_routine_pending(yes) priority: mandatory }\n\
    rule { head: timing(treat_now) when: stable_routine_pending(yes) priority: default }\n";

#[test]
fn a_defeated_derivation_is_labelled() {
    let (code, out) = verify("fc_defeat_binding", &format!("{PRECEDENCE}? timing($D)\n"));
    assert_eq!(
        code, 0,
        "a defeated derivation is still a sound step: {out}"
    );
    assert!(out.contains("\"defeated_answers\":1"), "{out}");
    assert!(
        out.contains("\"answer\":\"timing(treat_now)\",\"status\":\"defeated\""),
        "{out}"
    );
}

#[test]
fn a_ground_query_for_a_defeated_answer_is_labelled() {
    // Asking only for the loser must not hide that a rival defeats it.
    let (code, out) = verify(
        "fc_defeat_ground",
        &format!("{PRECEDENCE}? timing(treat_now)\n"),
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"defeated_answers\":1"), "{out}");
    assert!(
        out.contains("\"answer\":\"timing(treat_now)\",\"status\":\"defeated\""),
        "{out}"
    );
    // The winner was not asked for, so it is not reported as an answer.
    assert!(
        !out.contains("\"answer\":\"timing(await_culture)\""),
        "{out}"
    );
}

#[test]
fn a_missing_quote_pin_is_visible_but_does_not_fail() {
    let (code, out) = verify("fc_no_pin", "observe wet\n? wet\n");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("{\"verified\":true,\"fully_verified\":false,"),
        "{out}"
    );
    assert!(out.contains("\"reason\":null"), "{out}");
    assert!(out.contains("\"unchecked\":[]"), "{out}");
    assert!(!out.contains("\"quotes_unverified\":0,"), "{out}");
    assert!(out.contains("\"quotes_unverified\":"), "{out}");
}

#[test]
fn a_typo_query_beside_checked_work_still_fails() {
    for (tag, src) in [
        ("fc_typo_lr", "prior 0.2 for flu\n? flu\n? typo\n"),
        ("fc_typo_let", "let x = 1 + 1\n? typo\n"),
    ] {
        let (code, out) = verify(tag, src);
        assert_rejected(code, &out, "unproven_query");
        assert!(out.contains("\"unproven_queries\":[\"typo\"]"), "{out}");
    }
}

#[test]
fn a_withheld_formula_is_listed_as_unchecked() {
    let (code, out) = verify(
        "fc_withheld",
        "formulabook m {\n formula ratio(a, b) = a / b\n   requires nonzero(b)\n   \
         source \"x\" trust authoritative\n}\nobserve n(9)\nobserve d(0)\n\
         ? ratio(n, d)\nprior 0.2 for flu\n? flu\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"formula_abstention:ratio\""), "{out}");
}

#[test]
fn a_conflict_group_too_large_to_resolve_is_unchecked() {
    let mut src = String::from("functional p(d)\n");
    for i in 0..300 {
        src.push_str(&format!("relate p(a{i})\n"));
    }
    src.push_str("? p(a0)\n");
    let (code, out) = verify("fc_large_group", &src);
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"precedence:p(a0)\""), "{out}");
}

/// Precedence over many contexted rules used to rebuild the context order for
/// every comparison, which took tens of seconds at this size.
#[test]
fn a_large_contexted_conflict_group_still_resolves() {
    let mut src = String::from("functional p(d)\nrelate go(yes)\n");
    for i in 0..200 {
        src.push_str(&format!(
            "rule {{ head: p(a{i}) when: go(yes) priority: default context: c{i} }}\n"
        ));
    }
    for i in 0..3000 {
        src.push_str(&format!("relate filler(f{i})\n"));
    }
    src.push_str("? p(a0)\n");
    let (code, out) = verify("fc_contexts", &src);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"conflicting_answers\":1"), "{out}");
}

/// `1` and `1.0` print alike but are different conflict groups. A precedence
/// cache keyed on the printed form reused the first group's answer for the
/// second and dropped its defeat.
#[test]
fn groups_that_print_alike_do_not_share_a_precedence_result() {
    let (code, out) = verify(
        "fc_print_alike",
        "functional p(g, d)\nrelate go(yes)\n\
         rule { head: p(1, a) when: go(yes) priority: default }\n\
         rule { head: p(1.0, b) when: go(yes) priority: default }\n\
         rule { head: p(1.0, c) when: go(yes) priority: specific }\n\
         ? p(1, a)\n? p(1.0, b)\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"defeated_answers\":1"), "{out}");
}

const DOC: &str = "Fever raises the odds of sickness.";

/// A good pin and a fabricated one against the same snapshot bytes.
fn verify_pinned(tag: &str, template: &str) -> (i32, String) {
    let dir = scratch(tag);
    let hash = logic_engine::ContentHash::of(DOC.as_bytes())
        .as_hex()
        .to_string();
    let snapshots = dir.join("snapshots");
    std::fs::create_dir_all(&snapshots).unwrap();
    std::fs::write(snapshots.join(&hash), DOC).unwrap();
    let pin = |quote: &str| {
        format!(
            "\n    quote \"{quote}\" at 0 snapshot \"{hash}\"\n    source \"fixture\" \
             locator \"cas://doc\" trust authoritative"
        )
    };
    let src = template
        .replace("{good}", &pin("Fever raises the odds"))
        .replace("{bad}", &pin("FABRICATED claim"));
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .arg("--snapshots")
        .arg(&snapshots)
        .arg(&program)
        .output()
        .expect("run adj-verify");
    (
        out.status.code().expect("adj-verify exited"),
        String::from_utf8(out.stdout).unwrap(),
    )
}

/// The same program with an honest pin passes, so the rejections below are
/// about the fabricated span and nothing else.
#[test]
fn honest_evidence_pins_are_fully_verified() {
    let (code, out) = verify_pinned(
        "fc_quote_ok",
        "prior 0.1 for sick{good}\nobserve fever{good}\n\
         contributes 1000 from fever to sick{good}\n? sick\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"fully_verified\":true"), "{out}");
}

#[test]
fn a_fabricated_quote_on_an_observation_fails() {
    let (code, out) = verify_pinned(
        "fc_quote_observe",
        "prior 0.1 for sick{good}\nobserve fever{bad}\n\
         contributes 1000 from fever to sick{good}\n? sick\n",
    );
    assert_rejected(code, &out, "step_failed");
}

#[test]
fn a_fabricated_quote_under_joint_evidence_fails() {
    let (code, out) = verify_pinned(
        "fc_quote_joint",
        "prior 0.1 for sick{good}\nobserve fever{good}\nobserve cough{bad}\n\
         interacts 1000 when fever and cough for sick{good}\n? sick\n",
    );
    assert_rejected(code, &out, "step_failed");
}

#[test]
fn a_fabricated_quote_inside_an_evidence_proof_fails() {
    let (code, out) = verify_pinned(
        "fc_quote_proof",
        "prior 0.1 for sick{good}\nrelate thermometer(high){good}\n\
         rule {\n    head: fever\n    when: thermometer(high){bad}\n}\n\
         contributes 1000 from fever to sick{good}\n? sick\n",
    );
    assert_rejected(code, &out, "step_failed");
}

/// An observation with no pin must not downgrade the gate's own fabricated
/// quote from "missing" to "unchecked".
#[test]
fn an_unpinned_observation_does_not_hide_a_fabricated_gate_quote() {
    let (code, out) = verify_pinned(
        "fc_quote_gate",
        "prior 0.1 for sick{good}\nobserve temp(104)\n\
         contributes 1000 from temp > 100 to sick{bad}\n? sick\n",
    );
    assert_rejected(code, &out, "step_failed");
}

/// A truncated search for the context order drops every derived edge, which can
/// reverse which answer is labelled defeated.
#[test]
fn a_truncated_context_order_is_unchecked() {
    let (code, out) = verify(
        "fc_ctx_trunc",
        "functional ruling(x)\nrelate reverses(high, low)\n\
         rule { head: outranks_context($H, $L) when: reverses($H, $L) }\n\
         rule { head: outranks_context($A, $C) when: outranks_context($A, $B), outranks_context($B, $C) }\n\
         rule { head: ruling(allow) when: reverses(high, low) context: high }\n\
         rule { head: ruling(deny) when: reverses(high, low) priority: mandatory context: low }\n\
         ? ruling($X)\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"unchecked\":[\"precedence:"), "{out}");
}

#[test]
fn a_truncated_evidence_search_is_unchecked() {
    let (code, out) = verify(
        "fc_evidence_trunc",
        "prior 0.1 for sick\ncontributes 1000 from fever to sick\n\
         rule { head: fever when: fever }\nrelate thermometer(high)\n\
         rule { head: fever when: thermometer(high) }\n? sick\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"unchecked\":[\"evidence:fever\"]"), "{out}");
}

#[test]
fn a_gate_that_could_not_be_evaluated_is_unchecked() {
    let (code, out) = verify(
        "fc_gate_error",
        "prior 0.1 for sick\nobserve temp(104)\n\
         contributes 1000 from temp > 1 / 0 to sick\n? sick\n",
    );
    assert_rejected(code, &out, "unchecked_constructs");
    assert!(out.contains("\"unchecked\":[\"evaluation:temp\"]"), "{out}");
}

/// Four joined goals over 100 facts try a hundred million combinations and
/// find none. Only the widened precedence search does this: the query as asked
/// fails to unify with the rule's head value at once.
#[test]
fn a_runaway_precedence_search_gives_up() {
    let dir = scratch("fc_runaway");
    let mut src = String::from("functional r(k, v)\n");
    for i in 0..100 {
        src.push_str(&format!("relate d(x{i})\n"));
    }
    src.push_str(
        "rule { head: r(k, $A) when: d($A), d($B), d($C), d($D), never(x) }\n\
         relate r(k, zz)\n? r(k, zz)\n",
    );
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .arg(&program)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn adj-verify");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while child.try_wait().expect("poll").is_none() {
        if std::time::Instant::now() > deadline {
            child.kill().expect("kill");
            child.wait().expect("reap");
            panic!("adj-verify did not give up");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let out = child.wait_with_output().expect("output");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_rejected(out.status.code().unwrap(), &stdout, "unchecked_constructs");
}

/// Bindings share structure, so a few rules describe an answer with 2^15 nodes.
#[test]
fn an_exponentially_large_answer_is_not_built() {
    let mut src = String::from("relate p0(a)\n");
    for i in 1..=15 {
        src.push_str(&format!(
            "rule {{ head: p{i}(g($Y, $Y)) when: p{}($Y) }}\n",
            i - 1
        ));
    }
    src.push_str("functional top(k, v)\nrule { head: top(k, $Z) when: p15($Z) }\n? top(k, $V)\n");
    let (code, out) = verify("fc_term_size", &src);
    assert_rejected(code, &out, "unchecked_constructs");
}

/// A derived value with the same name as a hypothesis must not vouch for it.
#[test]
fn a_derived_name_does_not_cover_a_hypothesis() {
    let (code, out) = verify(
        "fc_let_name",
        "observe temp(98)\nlet flu = 1 + 1\ncontributes 1000 from temp > 100 to flu\n? flu\n",
    );
    assert_rejected(code, &out, "unproven_query");
}

/// The same fault in the CLI: losing the derived context order must not crown
/// the other answer.
#[test]
fn the_cli_crowns_no_answer_when_the_context_order_is_truncated() {
    let dir = scratch("fc_cli_ctx_trunc");
    let program = dir.join("case.adj");
    std::fs::write(
        &program,
        "functional timing($d, $v)\nrelate outranks_context(fed, state)\nobserve base\n\
         rule { head: timing(drug, early) when: base priority: mandatory context: state }\n\
         rule { head: timing(drug, late) when: base context: fed }\n\
         rule { head: outranks_context($a, $b) when: outranks_context($a, $b) }\n\
         ? timing(drug, $v)\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(&program)
        .output()
        .expect("run adj-lang-cli");
    assert!(out.status.success());
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let recall = &doc["recall"][0];
    let governance = &doc["governing"][0];
    assert_eq!(recall["abstained"], false);
    assert!(recall.get("abstention").is_none());
    assert_eq!(recall["answers"].as_array().unwrap().len(), 2);
    assert_eq!(governance["answers"].as_array().unwrap().len(), 2);
    assert_eq!(governance["has_conflict"], serde_json::Value::Null);
    assert_eq!(governance["abstention"]["reason"], "search_limit_exceeded");
    assert!(governance["answers"]
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["status"] == "conflict_peer"));
}

/// A symbolic solve folds its observed inputs into literals, so no
/// computation names them. Their quotes are still audited.
#[test]
fn fabricated_inputs_to_a_symbolic_solve_fail() {
    let (code, out) = verify_pinned(
        "fc_quote_symbolic",
        "formulabook demo {\n    symbolic r(voltage, current) { voltage == current * resistance } \
         for resistance{good}\n}\nobserve v(1200){bad}\nobserve i(3){bad}\n? r(v, i)\n",
    );
    assert_rejected(code, &out, "step_failed");
}

#[test]
fn a_fabricated_gate_threshold_fails() {
    let (code, out) = verify_pinned(
        "fc_quote_rhs",
        "prior 0.1 for flu{good}\nobserve temp(104){good}\nobserve cutoff(1){bad}\n\
         contributes 9 from temp > cutoff to flu{good}\n? flu\n",
    );
    assert_rejected(code, &out, "step_failed");
}

fn run_bounded(tag: &str, src: &str) -> (i32, String) {
    let dir = scratch(tag);
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    // A file, not a pipe: a long report would fill the pipe and block the child.
    let report = dir.join("report.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .arg(&program)
        .stdout(std::fs::File::create(&report).unwrap())
        .spawn()
        .expect("spawn adj-verify");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll") {
            break status;
        }
        if std::time::Instant::now() > deadline {
            child.kill().expect("kill");
            child.wait().expect("reap");
            panic!("adj-verify did not give up");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    (
        status.code().unwrap(),
        std::fs::read_to_string(&report).unwrap(),
    )
}

/// Aggregation never searches a joint member after a missing one, so neither
/// does the verifier.
#[test]
fn a_joint_member_after_a_missing_one_is_not_searched() {
    let mut src = String::new();
    for i in 0..300 {
        src.push_str(&format!("relate d(x{i})\n"));
    }
    src.push_str(
        "rule { head: e0(yes) when: d($a), d($b), d($c), nope($a, $b, $c) }\n\
         prior 0.5 for h\ninteracts 2 when missing and e0(yes) for h\n? h\n",
    );
    let (code, out) = run_bounded("fc_joint_stop", &src);
    assert_eq!(code, 0, "{out}");
}

/// A clause holding a very large term is charged for its size, not as one unit.
#[test]
fn a_precedence_search_over_huge_terms_gives_up() {
    let args: Vec<String> = (0..20_000).map(|i| format!("a{i}")).collect();
    let mut src = format!(
        "functional p(x)\nrelate big(f({}))\nrelate q(yyy)\nrelate p(zzz)\n",
        args.join(", ")
    );
    for i in 0..300 {
        src.push_str(&format!("relate d(x{i})\n"));
    }
    src.push_str(
        "rule { head: p($r) when: q($r), big($h), d($a), d($b), d($c), nope($a, $b, $c) }\n\
         ? p(zzz)\n",
    );
    let (code, out) = run_bounded("fc_huge_terms", &src);
    assert_rejected(code, &out, "unchecked_constructs");
}

/// A formula on the right of a gate sets the threshold, so its quote counts.
#[test]
fn a_fabricated_gate_threshold_formula_fails() {
    let (code, out) = verify_pinned(
        "fc_quote_rhs_formula",
        "formulabook demo {\n    formula idf(a) = a * 1{good}\n    formula cutoff(a) = a * 2{bad}\n}\n\
         prior 0.1 for flu{good}\nobserve temp(104){good}\nobserve base(2){good}\n\
         contributes 9 from idf(temp) > cutoff(base) to flu{good}\n? flu\n",
    );
    assert_rejected(code, &out, "step_failed");
}

/// Repeated observations must not make evidence checking quadratic.
#[test]
fn many_identical_observations_are_checked_once_each() {
    let mut src = "observe e(yes)\n".repeat(20_000);
    src.push_str("prior 0.2 for h\n");
    src.push_str(&"contributes 1.01 from e(yes) to h\n".repeat(100));
    src.push_str("? h\n");
    let (code, out) = run_bounded("fc_dup_observations", &src);
    assert_eq!(code, 0, "{}", &out[..out.len().min(400)]);
}

/// Walking a long context order costs budget, however many groups ask.
#[test]
fn a_long_context_order_walked_by_many_groups_gives_up() {
    let edges: Vec<String> = (0..20_000).map(|i| format!("c{i} > c{}", i + 1)).collect();
    let mut src = format!("context_order {{ {} }}\n", edges.join(", "));
    let mut queries = String::new();
    for k in 0..200 {
        src.push_str(&format!(
            "functional p{k}(x)\n\
             rule {{ head: p{k}($d) when: q{k}($d) context: c0 }}\n\
             rule {{ head: p{k}($d) when: r{k}($d) context: c1 }}\n\
             relate q{k}(a)\nrelate r{k}(b)\n"
        ));
        queries.push_str(&format!("? p{k}(a)\n"));
    }
    src.push_str(&queries);
    let (code, out) = run_bounded("fc_long_order", &src);
    assert_rejected(code, &out, "unchecked_constructs");
}
