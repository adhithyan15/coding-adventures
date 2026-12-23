//! A ground query whose search gave up says so (ADJ-RULE-SUBSTRATE, "A search
//! that gave up").

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use std::process::Command;

fn run(tag: &str, src: &str) -> (i32, String) {
    let dir = scratch(tag);
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(&program)
        .output()
        .expect("run adj-lang-cli");
    (
        out.status.code().expect("exited"),
        String::from_utf8(out.stdout).unwrap(),
    )
}

#[test]
fn a_self_recursive_ground_query_is_flagged() {
    let (code, out) = run("gt_rec", "rule { head: p when: p }\n? p\n");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"truncated_queries\":[\"p\"]"), "{out}");
    assert!(
        out.contains("\"reason\":\"search_limit_exceeded\""),
        "{out}"
    );
}

/// Evidence whose search gave up is treated as not observed, so the posterior
/// left it out. The decision must not read as settled.
#[test]
fn truncated_evidence_is_not_a_determinate_decision() {
    let (code, out) = run(
        "gt_ev",
        "prior 0.9 for sick\ncontributes 1000 from fever to sick\n\
         rule { head: fever when: fever }\n? sick\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"truncated_queries\":[\"sick\"]"), "{out}");
    assert!(!out.contains("\"type\":\"determinate\""), "{out}");
}

/// An observed fact answers the gate by itself, so the rule that would loop is
/// never needed.
#[test]
fn directly_observed_evidence_is_not_flagged() {
    let (code, out) = run(
        "gt_direct",
        "prior 0.9 for sick\nobserve fever\ncontributes 1000 from fever to sick\n\
         rule { head: fever when: fever }\n? sick\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("truncated_queries"), "{out}");
    assert!(out.contains("\"type\":\"determinate\""), "{out}");
}

/// Aggregation gives up on a joint set at its first unobserved member, so a
/// runaway search behind a later member cannot bear on the decision.
#[test]
fn members_after_an_unobserved_one_are_not_searched() {
    let (code, out) = run(
        "gt_joint",
        "prior 0.5 for h\ninteracts 2 when nothing and loop for h\n\
         rule { head: loop when: loop }\n? h\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("truncated_queries"), "{out}");
}

#[test]
fn explain_says_when_a_search_was_cut_short() {
    let dir = scratch("gt_explain");
    let program = dir.join("case.adj");
    std::fs::write(&program, "rule { head: p when: p }\n? p\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg("--explain")
        .arg(&program)
        .output()
        .expect("run adj-lang-cli");
    let out = String::from_utf8(out.stdout).unwrap();
    assert!(out.contains("Search limit reached for \"p\""), "{out}");
}

/// A query with a prior is decided from its evidence, so no extra search is
/// spent on proving the query itself.
#[test]
fn an_aggregated_query_is_not_searched_on_its_own() {
    let (code, out) = run(
        "gt_prior_self",
        "prior 0.9 for p\nrule { head: p when: p }\n? p\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("truncated_queries"), "{out}");
}

/// Without clauses the query is probed, within a budget.
#[test]
fn a_runaway_join_behind_a_plain_query_is_flagged_not_exhausted() {
    let mut src = String::new();
    for i in 0..200 {
        src.push_str(&format!("relate d(x{i})\n"));
    }
    src.push_str("rule { head: h when: d($a), d($b), d($c), nope($a, $b, $c) }\n? h\n");
    let (code, out) = run("gt_join", &src);
    assert_eq!(code, 0, "{}", &out[..out.len().min(400)]);
    assert!(out.contains("\"truncated_queries\":[\"h\"]"), "{out}");
}

/// An observed member settles an uncertainty marker, so a search behind another
/// member of its domain has no bearing.
#[test]
fn an_observed_member_settles_an_uncertainty_domain() {
    let (code, out) = run(
        "gt_marker",
        "observe seen\nrule { head: loop when: loop }\nprior 0.9 for d\n\
         contributes 3.0 from seen to d\nuncertain { seen, loop } for d\n? d\n",
    );
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("truncated_queries"), "{out}");
}

/// The queries share one allowance for their own searches.
#[test]
fn plain_queries_share_one_search_budget() {
    let mut src = String::new();
    for i in 0..300 {
        src.push_str(&format!("relate d(x{i})\n"));
    }
    for i in 0..3_000 {
        src.push_str(&format!("relate e(z{i}, m)\n"));
    }
    src.push_str(
        "rule { head: h when: d($a), d($b), e($a, k) }\n\
         rule { head: k when: d($a), nope($a, $a, $a) }\n? h\n? k\n",
    );
    let (code, out) = run("gt_shared", &src);
    assert_eq!(code, 0, "{}", &out[..out.len().min(400)]);
    assert!(out.contains("\"truncated_queries\":[\"h\",\"k\"]"), "{out}");
}

/// Every clause tried against a goal copies the goal, so a large one is paid
/// for each time.
#[test]
fn a_large_goal_is_charged_on_every_attempt() {
    let args: Vec<String> = (0..2_000).map(|i| format!("a{i}")).collect();
    let mut src = String::new();
    for i in 0..16 {
        src.push_str(&format!("relate n(c{i})\n"));
    }
    for i in 0..500 {
        src.push_str(&format!("relate h(z{i}, m)\n"));
    }
    src.push_str(&format!(
        "rule {{ head: q when: n($i), n($j), h(f({}), k) }}\n? q\n",
        args.join(", ")
    ));
    let (code, out) = run("gt_wide", &src);
    assert_eq!(code, 0, "{}", &out[..out.len().min(400)]);
    assert!(out.contains("\"truncated_queries\":[\"q\"]"), "{out}");
}

fn run_within(tag: &str, src: &str, seconds: u64) -> String {
    let dir = scratch(tag);
    let program = dir.join("case.adj");
    std::fs::write(&program, src).unwrap();
    let report = dir.join("report.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(&program)
        .stdout(std::fs::File::create(&report).unwrap())
        .spawn()
        .expect("spawn adj-lang-cli");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while child.try_wait().expect("poll").is_none() {
        if std::time::Instant::now() > deadline {
            child.kill().expect("kill");
            child.wait().expect("reap");
            panic!("adj-lang-cli did not finish");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    std::fs::read_to_string(&report).unwrap()
}

/// Shared bindings describe a term exponentially larger than the program, and
/// one unification can walk all of it.
#[test]
fn a_doubling_binding_chain_is_cut_off_inside_unification() {
    let n = 30;
    let list = |f: &dyn Fn(usize) -> String| (1..=n).map(f).collect::<Vec<_>>().join(", ");
    let src = format!(
        "rule {{ head: r({}) when: seed({}) }}\nrule {{ head: top when: r({}) }}\n? top\n",
        list(&|i| format!("$Z{i}, $Z{i}")),
        list(&|i| format!("$Z{i}")),
        list(&|i| format!("$X{i}, f($X{}, $X{})", i - 1, i - 1)),
    );
    let out = run_within("gt_double", &src, 20);
    assert!(out.contains("\"truncated_queries\":[\"top\"]"), "{out}");
}

/// Binding many variables in one clause head costs each one once, not the whole
/// substitution each time.
#[test]
fn a_wide_clause_head_unifies_in_linear_time() {
    let xs: Vec<String> = (0..1_000).map(|i| format!("$X{i}")).collect();
    let xs = xs.join(", ");
    let ones = vec!["a"; 1_000].join(", ");
    let mut src = format!(
        "rule {{ head: big({xs}, z) when: seed({xs}) }}\n\
         rule {{ head: top when: n($I), big({ones}, y) }}\n"
    );
    for i in 0..2_000 {
        src.push_str(&format!("observe n(c{i})\n"));
    }
    src.push_str("? top\n");
    run_within("gt_wide_head", &src, 20);
}

/// Repeating one variable across a wide head binds it into a long chain, and
/// every later use follows the chain again.
#[test]
fn following_long_binding_chains_is_charged() {
    let n = 2_000;
    let hs: Vec<String> = (0..n).map(|i| format!("$H{i}")).collect();
    let hs = hs.join(", ");
    let xs = vec!["$X"; n].join(", ");
    let ones = vec!["a"; n].join(", ");
    let mut src = format!("observe base({ones})\n");
    for i in 0..100 {
        src.push_str(&format!("observe t(x{i})\n"));
    }
    src.push_str(&format!(
        "rule {{ head: r({hs}) when: base({hs}) }}\n\
         rule {{ head: q when: t($K), r({xs}), never(k) }}\n? q\n"
    ));
    let out = run_within("gt_chain", &src, 30);
    assert!(out.contains("\"truncated_queries\":[\"q\"]"), "{out}");
}
