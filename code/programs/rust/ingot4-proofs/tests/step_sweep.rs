//! VER04y slice 9: the mutation sweep of the Warrant `step` model, and tests of the test.
//!
//! The full sweep is the BUILD's `check-step-mutation` line, which holds the receipt byte for
//! byte. Here: the catalogue, one edit of each outcome, the negative controls that show a
//! survivor is reported and never passed, and the parts of the committed receipt that can be
//! checked without running the sweep again.

use coding_adventures_warrant_grammar::checker::CheckedWarrantModule;
use coding_adventures_warrant_grammar::parser::WarrantFile;
use ingot4_proofs::cli::{parse, run_step_mutation, Cmd};
use ingot4_proofs::cpu;
use ingot4_proofs::cpu_spec::TopLayout;
use ingot4_proofs::step_sweep::{
    apply, edits, judge_edit, judge_witness, run_strided, sweep, Budget, Certificate, ClaimRefuter,
    Discharge, Edit, EditResult, Engines, FullDischarge, NetlistRefuter, Outcome, Refuter, Report,
    Witness, DEFAULT_RECEIPT, DOCUMENT, MAX_EDITS,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The netlist side of the sweep, built once.
fn netlist() -> &'static (hnl_aig::CutAig, TopLayout) {
    static N: OnceLock<(hnl_aig::CutAig, TopLayout)> = OnceLock::new();
    N.get_or_init(|| {
        let net = cpu::flat_top(12).expect("netlist");
        let layout = TopLayout::of(&net).expect("layout");
        (hnl_aig::import(&net).expect("import"), layout)
    })
}

fn all_edits() -> &'static Vec<Edit> {
    static E: OnceLock<Vec<Edit>> = OnceLock::new();
    E.get_or_init(|| edits(DOCUMENT, "isa_step").expect("catalogue"))
}

fn edit(id: &str) -> &'static Edit {
    all_edits()
        .iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("no edit {id}"))
}

/// The engines of the committed sweep, the netlist optional.
fn engines<'e>(netlist: &'e [&'e dyn Refuter]) -> Engines<'e> {
    Engines {
        replay: &[&ClaimRefuter],
        discharge: &FullDischarge,
        netlist,
    }
}

fn judged(id: &str, engines: &Engines<'_>) -> Outcome {
    judge_edit(DOCUMENT, edit(id), engines, Budget::default()).expect(id)
}

/// A discharge that answers without looking.
struct Gives(&'static str);
impl Discharge for Gives {
    fn code(&self, _: &str) -> String {
        self.0.to_string()
    }
}

#[test]
fn the_catalogue_covers_every_model_of_step_and_no_other() {
    let all = all_edits();
    let ids: BTreeSet<&str> = all.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids.len(), all.len(), "ids are unique");
    let models: BTreeSet<&str> = all.iter().filter_map(|e| e.id.split('/').next()).collect();
    for m in [
        "hi",
        "lo",
        "carry_bit",
        "two_byte",
        "reg_read",
        "add5",
        "jcn_any",
        "sub5",
        "jcn_taken",
        "isa_top",
        "isa_pc",
        "isa_acc",
        "isa_cy",
        "isa_r0",
        "isa_r15",
        "isa_stack0",
        "isa_stack2",
        "isa_sp",
        "isa_halted",
        "isa_step",
    ] {
        assert!(models.contains(m), "{m} has no edit");
    }
    assert!(!models
        .iter()
        .any(|m| m.starts_with("u_") || *m == "isa_inv"));
    // Every edit changes the text, and no two edits make the same document.
    let mut texts = BTreeSet::new();
    for e in all.iter() {
        let text = apply(DOCUMENT, e).expect("applies");
        assert_ne!(text, DOCUMENT, "{}", e.id);
        assert!(texts.insert(text), "{} repeats an earlier edit", e.id);
    }
    assert!(all.len() > 5_000, "{}", all.len());
    // The operators of the module header, each present; `swap-branches` is `negate`.
    let operators: BTreeSet<&str> = all.iter().map(|e| e.operator).collect();
    let want = [
        "bool",
        "callee",
        "drop-not",
        "dual",
        "field",
        "index",
        "literal",
        "negate",
        "operand-false",
        "operand-not",
        "operand-true",
        "param",
        "stuck-false",
        "stuck-true",
        "swap-args",
        "window",
    ];
    assert_eq!(operators.into_iter().collect::<Vec<_>>(), want);
    assert!(edits(DOCUMENT, "no_such_model").is_err());
    assert!(edits("not a document", "isa_step").is_err());
}

/// The text each `callee` edit of `model` puts in place of `from`.
fn callees(model: &str, from: &str) -> BTreeSet<String> {
    all_edits()
        .iter()
        .filter(|e| e.operator == "callee" && e.id.starts_with(&format!("{model}/")))
        .filter(|e| DOCUMENT.get(e.replace[0].0..e.replace[0].1) == Some(from))
        .map(|e| e.replace[0].2.clone())
        .collect()
}

#[test]
fn calls_and_references_are_replaced_by_every_other_of_the_same_type() {
    assert!(callees("isa_acc", "hi").contains("lo"));
    assert!(callees("isa_acc", "lo").contains("hi"));
    assert!(callees("isa_cy", "add5").contains("sub5"));
    assert!(callees("isa_cy", "sub5").contains("add5"));
    // A bare parameter: every other one of its type.
    let into: BTreeSet<&str> = all_edits()
        .iter()
        .filter(|e| e.operator == "param" && e.id.starts_with("reg_read/"))
        .filter(|e| DOCUMENT.get(e.replace[0].0..e.replace[0].1) == Some("r0"))
        .map(|e| e.replace[0].2.as_str())
        .collect();
    assert!(into.contains("r1") && into.contains("r15") && into.contains("n"));
    // A field: any other field of its type, not only the next one.
    let into: BTreeSet<&str> = all_edits()
        .iter()
        .filter(|e| e.operator == "field" && e.id.starts_with("isa_r0/"))
        .filter(|e| DOCUMENT.get(e.replace[0].0..e.replace[0].1) == Some("s.acc"))
        .map(|e| e.replace[0].2.as_str())
        .collect();
    assert!(into.contains("s.r0") && into.contains("s.r9") && !into.contains("s.pc"));
}

/// `dual` is made on the tree: the operator of the inner `a or b or c` becomes `and` without
/// taking `b` away from `a`, and a call that would recurse is not an edit.
#[test]
fn a_dual_cannot_re_associate_and_a_recursive_callee_is_no_edit() {
    let doc = concat!(
        "warrant t v1 profile machine\n",
        "  model either(a: Bool, b: Bool, c: Bool, d: Bool) -> Bool = a or b or c or d\n",
    );
    let got = edits(doc, "either").expect("catalogue");
    let duals: Vec<String> = got
        .iter()
        .filter(|e| e.operator == "dual")
        .map(|e| apply(doc, e).expect("applies"))
        .collect();
    assert!(
        duals
            .iter()
            .any(|t| t.ends_with("((a or b) and (c)) or d\n")),
        "{duals:?}"
    );
    let doc = concat!(
        "warrant t v1 profile machine\n",
        "  model low(a: Bool) -> Bool = a\n",
        "  model mid(a: Bool) -> Bool = low(a)\n",
        "  model top(a: Bool) -> Bool = mid(a)\n",
    );
    let got = edits(doc, "top").expect("catalogue");
    let calls: Vec<String> = got
        .iter()
        .filter(|e| e.operator == "callee")
        .map(|e| format!("{} {}", e.id, e.replace[0].2))
        .collect();
    // `mid` may call nothing else (`top` would recurse); `top` may call `low`.
    assert_eq!(calls, ["top/0/callee low"]);
}

#[test]
fn a_bad_edit_range_is_an_error() {
    for replace in [
        vec![(5, 6, String::new()), (0, 1, String::new())],
        vec![(0, 10_000_000, String::new())],
    ] {
        let bad = Edit {
            id: "x".to_string(),
            operator: "x",
            replace,
        };
        assert!(apply(DOCUMENT, &bad).is_err());
    }
}

#[test]
fn each_outcome_has_an_edit_that_gives_it() {
    let (cut, layout) = netlist();
    let net = NetlistRefuter { cut, layout };
    let nets: [&dyn Refuter; 1] = [&net];
    let all = engines(&nets);
    // A rule of the ISA alone: the claim's own micro-architecture disagrees at the point.
    assert_eq!(judged("isa_halted/0/dual", &all), Outcome::Caught("claim"));
    // A helper both machines call: the claim accepts it, so only the netlist refutes it.
    assert_eq!(
        judged("jcn_any/0/dual", &all),
        Outcome::Netlist("ok".to_string())
    );
    // The netlist differs, and the discharge refuses without a counterexample: both are said.
    assert_eq!(
        judged("two_byte/0/dual", &all),
        Outcome::Netlist("W0820".to_string())
    );
    assert_eq!(
        judged("isa_cy/21/swap-args", &all),
        Outcome::Equivalent(Certificate::SatEqual)
    );
    assert_eq!(
        judged("isa_stack2/38/literal", &all),
        Outcome::Equivalent(Certificate::InvEqual)
    );
    let refused = all_edits()
        .iter()
        .filter(|e| e.operator == "window")
        .map(|e| judge_edit(DOCUMENT, e, &all, Budget::default()).expect("judged"))
        .find(|o| matches!(o, Outcome::IllTyped(c) if c == "W0301"));
    assert!(refused.is_some(), "a shifted window can leave the value");
}

/// The review's blocking finding: the miter sees only `isa_step`, and an edit of `two_byte`
/// that leaves it unchanged can still break `done1` and `fetch_only`. Judged on the miter
/// alone (a discharge that says `ok`) such an edit looks equivalent; discharged, it is caught.
#[test]
fn a_miter_equal_edit_that_breaks_the_claim_is_caught_not_equivalent() {
    let blind = Engines {
        replay: &[],
        discharge: &Gives("ok"),
        netlist: &[],
    };
    let full = engines(&[]);
    let fooled: Vec<&str> = all_edits()
        .iter()
        .filter(|e| e.id.starts_with("two_byte/"))
        .filter(|e| {
            let seen = judge_edit(DOCUMENT, e, &blind, Budget::default()).expect("judged");
            matches!(seen, Outcome::Equivalent(_))
        })
        .map(|e| e.id.as_str())
        .collect();
    assert!(fooled.len() >= 5, "{fooled:?}");
    for id in fooled {
        assert_eq!(judged(id, &full), Outcome::Caught("full-discharge"), "{id}");
    }
}

/// The negative control of the sweep: without the netlist, an edit of a shared helper that
/// the claim accepts is refuted by nothing, and it is reported as a survivor.
#[test]
fn without_the_netlist_a_shared_helper_edit_survives() {
    let got = judged("jcn_any/0/dual", &engines(&[]));
    assert!(
        matches!(&got, Outcome::Survivor(w) if w.contains("the discharge gives ok")),
        "{got:?}"
    );
}

/// A discharge that gives neither `ok` nor `W0818` settles nothing, whatever the miter said.
#[test]
fn any_other_discharge_code_is_a_survivor() {
    // With the REAL netlist. `jcn_any/0/dual` passes the claim at the witness point and the
    // netlist refutes it, so the only thing between these codes and a netlist catch is the
    // rule that the netlist is asked after `ok` or `W0820` and nothing else.
    let (cut, layout) = netlist();
    let net = NetlistRefuter { cut, layout };
    let nets: [&dyn Refuter; 1] = [&net];
    for code in ["W0813", "W0819", "W0821", "W0001", "garbage"] {
        let odd = Engines {
            replay: &[&ClaimRefuter],
            discharge: &Gives(code),
            netlist: &nets,
        };
        let got = judged("jcn_any/0/dual", &odd);
        assert!(
            matches!(&got, Outcome::Survivor(w) if w.contains(code)),
            "{code}: {got:?}"
        );
    }
    // The two verdicts do reach it.
    for code in ["ok", "W0820"] {
        let verdict = Engines {
            replay: &[&ClaimRefuter],
            discharge: &Gives(code),
            netlist: &nets,
        };
        assert_eq!(
            judged("jcn_any/0/dual", &verdict),
            Outcome::Netlist(code.to_string())
        );
    }
    for code in ["W0819", "W0821"] {
        let odd = Engines {
            replay: &[],
            discharge: &Gives(code),
            netlist: &[],
        };
        // Miter-equal, and miter-different.
        for id in ["isa_cy/21/swap-args", "isa_halted/0/dual"] {
            let got = judged(id, &odd);
            assert!(
                matches!(&got, Outcome::Survivor(w) if w.contains(code)),
                "{id}: {got:?}"
            );
        }
    }
    let refutes = Engines {
        replay: &[],
        discharge: &Gives("W0818"),
        netlist: &[],
    };
    assert_eq!(
        judged("isa_halted/0/dual", &refutes),
        Outcome::Caught("full-discharge")
    );
}

/// Only a type error (W0301) is "ill-typed". Another refusal of the front end is a survivor.
#[test]
fn a_front_end_refusal_that_is_not_a_type_error_is_a_survivor() {
    let at = DOCUMENT.find("isa_reset()\n").expect("a call");
    let broken = Edit {
        id: "x/0/broken".to_string(),
        operator: "broken",
        replace: vec![(at, at, "(".to_string())],
    };
    let got = judge_edit(DOCUMENT, &broken, &engines(&[]), Budget::default()).expect("judged");
    assert!(
        matches!(&got, Outcome::Survivor(w) if w.contains("the front end refuses")),
        "{got:?}"
    );
}

/// A budget that runs out is a survivor, not a catch.
#[test]
fn a_starved_budget_is_a_survivor() {
    let budget = Budget {
        conflicts: 0,
        ..Budget::default()
    };
    let starved = all_edits()
        .iter()
        .filter(|e| e.id.starts_with("isa_acc/"))
        .take(40)
        .map(|e| judge_edit(DOCUMENT, e, &engines(&[]), budget).expect("judged"))
        .find(|o| matches!(o, Outcome::Survivor(w) if w.contains("no verdict")));
    assert!(starved.is_some());
}

/// A refuter that answers without looking, to see that the driver asks in order.
struct Says(&'static str, bool);
impl Refuter for Says {
    fn name(&self) -> &'static str {
        self.0
    }
    fn refutes(
        &self,
        _: &WarrantFile<'_>,
        _: &CheckedWarrantModule,
        w: &Witness,
    ) -> Result<bool, String> {
        assert_ne!(
            w.original, w.edited,
            "only a confirmed witness reaches a refuter"
        );
        Ok(self.1)
    }
}

#[test]
fn the_first_refuter_that_refutes_is_named() {
    let (no, yes) = (Says("no", false), Says("yes", true));
    let replay: [&dyn Refuter; 2] = [&no, &yes];
    let two = Engines {
        replay: &replay,
        discharge: &Gives("ok"),
        netlist: &[],
    };
    assert_eq!(judged("isa_halted/0/dual", &two), Outcome::Caught("yes"));
}

/// The netlist refuter is itself checked: it must agree with the unedited model before its
/// disagreement with the edited one counts.
#[test]
fn a_netlist_read_through_the_wrong_flops_is_an_error_not_a_catch() {
    let (cut, layout) = netlist();
    let mut wrong = layout.clone();
    std::mem::swap(&mut wrong.acc, &mut wrong.regs[0]);
    let net = NetlistRefuter {
        cut,
        layout: &wrong,
    };
    // `ADD`, `LD` and friends move data between ACC and R0: some edit's witness shows it.
    let nets: [&dyn Refuter; 1] = [&net];
    let only_netlist = Engines {
        replay: &[],
        discharge: &Gives("ok"),
        netlist: &nets,
    };
    let error = all_edits()
        .iter()
        .filter(|e| e.id.starts_with("isa_acc/"))
        .take(60)
        .find_map(|e| judge_edit(DOCUMENT, e, &only_netlist, Budget::default()).err());
    assert!(error.is_some_and(|e| e.contains("harness is wrong")));
}

#[test]
fn a_strided_sweep_has_no_survivor_and_the_engine_agrees() {
    let (cut, layout) = netlist();
    let net = NetlistRefuter { cut, layout };
    let nets: [&dyn Refuter; 1] = [&net];
    let r = sweep(DOCUMENT, "test", &engines(&nets), 40, Budget::default()).unwrap();
    assert_eq!(r.failures(), Vec::<String>::new());
    assert!(!r.engine.is_empty());
    assert!(
        r.engine.iter().all(|(_, code)| code == "W0818"),
        "{:?}",
        r.engine
    );
    let text = r.render();
    assert!(text.starts_with("ingot4-step-mutation 2\n"), "{text}");
    assert!(text.contains(" survivors 0\n"), "{text}");
    assert_eq!(hw_proof::labels::forbidden_word_in(&text), None);
}

fn report(outcomes: Vec<Outcome>, engine: &str) -> Report {
    Report {
        document: "d".to_string(),
        netlist: "n".to_string(),
        results: outcomes
            .into_iter()
            .enumerate()
            .map(|(k, outcome)| EditResult {
                id: format!("m/{k}/x"),
                outcome,
            })
            .collect(),
        engine: vec![("m/0/x".to_string(), engine.to_string())],
    }
}

#[test]
fn survivors_and_an_engine_that_does_not_refute_fail_the_report() {
    let fine = report(
        vec![
            Outcome::Caught("claim"),
            Outcome::Netlist("ok".to_string()),
            Outcome::Equivalent(Certificate::ExtEqual),
            Outcome::IllTyped("W0301".to_string()),
            Outcome::Caught("full-discharge"),
            Outcome::Equivalent(Certificate::SatEqual),
            Outcome::Equivalent(Certificate::InvEqual),
            Outcome::Caught("other"),
        ],
        "W0818",
    );
    assert!(fine.failures().is_empty());
    let text = fine.render();
    assert!(text.contains("edits 8 well-typed 7 ill-typed 1 caught-claim 2 of-which-full-discharge 1 caught-netlist 1 sat-equal 1 inv-equal 1 ext-equal 1 survivors 0"), "{text}");
    for line in [
        "m/1/x caught netlist rung tested discharge ok\n",
        "m/2/x equivalent ext-equal rung checked under inv=isa_inv\n",
        "m/4/x caught claim rung tested by full-discharge W0818\n",
        "m/5/x equivalent sat-equal rung checked\n",
        "m/6/x equivalent inv-equal rung checked under inv=isa_inv\n",
        "m/7/x caught other rung tested\n",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(!text.contains("m/0/x caught claim"));
    // Exactly `W0818`: an accepting engine and one with another code both fail.
    for code in ["ok", "W0820"] {
        let bad = report(vec![Outcome::Survivor("no verdict".to_string())], code);
        let f = bad.failures();
        assert_eq!(f.len(), 2, "{f:?}");
        assert!(f[1].ends_with(code), "{f:?}");
        assert!(bad.render().contains("m/0/x survivor no_verdict\n"));
    }
}

#[test]
fn the_commands_parse_write_compare_and_fail_closed() {
    let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        parse(&args(&["gen-step-mutation"])),
        Some(Cmd::GenStepMutation(PathBuf::from(DEFAULT_RECEIPT)))
    );
    assert_eq!(
        parse(&args(&["check-step-mutation", "--receipt", "r"])),
        Some(Cmd::CheckStepMutation(PathBuf::from("r")))
    );
    assert_eq!(parse(&args(&["check-step-mutation", "--sample"])), None);

    let dir = std::env::temp_dir().join(format!("step-sweep-{}", std::process::id()));
    let path = dir.join("r.txt");
    let good = || Ok(report(vec![Outcome::Caught("claim")], "W0818"));
    let bad = || Ok(report(vec![Outcome::Survivor("x".to_string())], "W0818"));
    // Nothing is committed yet: `check` is a file error, a survivor writes nothing.
    assert_eq!(run_step_mutation(&path, true, good).0, 2);
    assert_eq!(run_step_mutation(&path, false, bad).0, 1);
    assert!(!path.exists());
    assert_eq!(run_step_mutation(&path, false, good).0, 0);
    assert_eq!(run_step_mutation(&path, true, good).0, 0);
    assert_eq!(run_step_mutation(&path, true, bad).0, 1);
    let other = || Ok(report(vec![Outcome::Netlist("ok".to_string())], "W0818"));
    let (code, _, errors) = run_step_mutation(&path, true, other);
    assert!(code == 1 && errors[0].contains("stale"), "{errors:?}");
    let broken = || Err("boom".to_string());
    assert_eq!(run_step_mutation(&path, false, broken).0, 1);
    assert_eq!(run_step_mutation(&dir.join("../r"), false, good).0, 2);
    // A receipt that cannot be written: its parent is a file.
    assert_eq!(run_step_mutation(&path.join("r"), false, good).0, 2);
    std::fs::remove_dir_all(&dir).ok();
}

/// The parts of the committed receipt that need no sweep: it names this document, it counts
/// this catalogue, it records no survivor, and every edit it lists is one of the catalogue.
/// That the whole file is what the sweep produces, byte for byte, is the BUILD's
/// `check-step-mutation` line; running it a second time here would only cost the same minutes.
#[test]
fn the_committed_receipt_names_this_document_and_catalogue() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DEFAULT_RECEIPT);
    let text = std::fs::read_to_string(path).expect("the committed receipt");
    let sha = coding_adventures_sha256::sha256_hex(DOCUMENT.as_bytes());
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("ingot4-step-mutation 2"));
    assert_eq!(
        lines.next(),
        Some(format!("document warrant:{sha}").as_str())
    );
    let totals = text
        .lines()
        .find(|l| l.starts_with("edits "))
        .expect("the totals");
    let count = format!("edits {} ", all_edits().len());
    assert!(totals.starts_with(&count), "{totals}");
    assert!(totals.ends_with(" survivors 0"), "{totals}");
    // Every line that names an edit: `engine <id> ..` and `<id> <outcome> ..`.
    let ids: BTreeSet<&str> = all_edits().iter().map(|e| e.id.as_str()).collect();
    let mut listed = 0;
    for line in text.lines() {
        let mut words = line.split(' ');
        let id = match words.next() {
            Some("engine") => words.next().unwrap_or(""),
            Some(w) if w.matches('/').count() == 2 && w.starts_with(char::is_alphabetic) => w,
            _ => continue,
        };
        // The `mutation` header line names the netlist, not an edit.
        if id == "mutation" {
            continue;
        }
        assert!(ids.contains(id), "{line}");
        assert!(!line.contains(" survivor "), "{line}");
        listed += 1;
    }
    assert!(listed > 100, "{listed}");
}

/// The wiring of the committed sweep (the document, the netlist, the three engines), over a
/// few edits of it.
#[test]
fn a_far_strided_run_uses_the_committed_engines() {
    let r = run_strided(1_000).expect("runs");
    assert_eq!(r.results.len(), all_edits().len().div_ceil(1_000));
    assert_eq!(r.failures(), Vec::<String>::new());
    assert_eq!(
        r.document,
        coding_adventures_sha256::sha256_hex(DOCUMENT.as_bytes())
    );
    assert!(r.netlist.starts_with("module ingot4_top_w12 netlist "));
}

/// An edit of `isa_acc` that replaces `from`, which the document holds once in that model,
/// by `to`. It is written by hand: no operator of the catalogue reads the second byte where
/// the original did not.
fn in_isa_acc(from: &str, to: &str) -> Edit {
    let model = DOCUMENT.find("model isa_acc(").expect("isa_acc");
    let at = model + DOCUMENT[model..].find(from).expect(from);
    Edit {
        id: "isa_acc/0/by-hand".to_string(),
        operator: "by-hand",
        replace: vec![(at, at + from.len(), to.to_string())],
    }
}

/// `ext-equal`, and only where it is due. `LDM` (`hi` 13) is one byte long, so it has no
/// second byte: an edit that reads `b2` there differs from the original as a function (at
/// `b2 != 0`) yet not on any instruction `ext` produces. The same reading of `b2` in the
/// ladder's last arm is a different matter, because `FIM`, `JCN`, `JUN` and `JMS` reach it
/// and their second byte is real.
#[test]
fn an_edit_of_the_second_byte_of_a_one_byte_instruction_is_ext_equal() {
    let engines = engines(&[]);
    let ignored = in_isa_acc(
        "then lo(e.b1)\n",
        "then bit_xor(lo(e.b1), extract<3,0>(e.b2))\n",
    );
    assert_eq!(
        judge_edit(DOCUMENT, &ignored, &engines, Budget::default()),
        Ok(Outcome::Equivalent(Certificate::ExtEqual))
    );
    let read = in_isa_acc("else s.acc)", "else bit_xor(s.acc, extract<3,0>(e.b2)))");
    assert_eq!(
        judge_edit(DOCUMENT, &read, &engines, Budget::default()),
        Ok(Outcome::Caught("claim"))
    );
}

/// The guard before the refuters: if the evaluator gives the same next state for both
/// documents at the solver's point, the solver's model is not borne out. No refuter is asked,
/// and the edit is a survivor. The point is built by hand, since a sound solver and
/// evaluator do not produce one.
#[test]
fn an_unconfirmed_witness_is_a_survivor() {
    let yes = Says("yes", true);
    let replay: [&dyn Refuter; 1] = [&yes];
    let eager = Engines {
        replay: &replay,
        discharge: &Gives("W0818"),
        netlist: &replay,
    };
    let same = Witness {
        state: vec![false; 120],
        b1: 0,
        b2: 0,
        test: false,
        original: vec![true],
        edited: vec![true],
    };
    let got = warrant_machine::load::with_document(DOCUMENT.as_bytes(), |file, checked| {
        judge_witness((file, checked), DOCUMENT, &same, &eager)
    })
    .expect("the document loads");
    assert!(
        matches!(&got, Ok(Outcome::Survivor(w)) if w.contains("does not confirm")),
        "{got:?}"
    );
}

/// The edited `step` may not fit where the original does. That is no verdict, so the edit is
/// a survivor. The budget is found, not written down: the least number of AND nodes that
/// holds an unchanged document, which a much larger edited `step` then exceeds.
#[test]
fn an_edited_step_over_the_node_budget_is_a_survivor() {
    let same = Edit {
        id: "x/0/nothing".to_string(),
        operator: "nothing",
        replace: Vec::new(),
    };
    let blind = Engines {
        replay: &[],
        discharge: &Gives("ok"),
        netlist: &[],
    };
    let with = |edit: &Edit, ands| {
        let budget = Budget {
            ands,
            ..Budget::default()
        };
        judge_edit(DOCUMENT, edit, &blind, budget)
    };
    let (mut low, mut high) = (0, Budget::default().ands);
    while low + 1 < high {
        let mid = (low + high) / 2;
        match with(&same, mid) {
            Ok(Outcome::Equivalent(_)) => high = mid,
            _ => low = mid,
        }
    }
    let term = " + concat(extract<7,0>(s.pc), s.acc)".repeat(24);
    let sum = format!("then s.pc + bits<12>(2){term}");
    let at = DOCUMENT
        .find("else if two_byte(e.b1) then s.pc + bits<12>(2)")
        .expect("the arm of isa_pc")
        + "else if two_byte(e.b1) ".len();
    let big = Edit {
        id: "x/0/big".to_string(),
        operator: "big",
        replace: vec![(at, at + "then s.pc + bits<12>(2)".len(), sum)],
    };
    let got = with(&big, high);
    assert!(
        matches!(&got, Ok(Outcome::Survivor(w)) if w.contains("AND")),
        "{got:?}"
    );
}

/// A document with more edits than the sweep takes is an error, not a shorter sweep.
#[test]
fn a_catalogue_over_its_bound_is_an_error() {
    let mut doc = String::from("warrant t v1 profile machine\n");
    let sum = vec!["bits<16>(1)"; 32].join(" + ");
    let per_model = 32 * 16;
    let models = MAX_EDITS / per_model + 1;
    for k in 0..models {
        let call = if k == 0 {
            "a".to_string()
        } else {
            format!("m{}(a)", k - 1)
        };
        doc.push_str(&format!(
            "  model m{k}(a: Bits<16>) -> Bits<16> = {call} + {sum}\n"
        ));
    }
    let got = edits(&doc, &format!("m{}", models - 1));
    assert!(
        got.as_ref().is_err_and(|e| e.contains("more than")),
        "{:?}",
        got.map(|e| e.len())
    );
}

/// The claim is replayed from a state of the micro-architecture built from the witness. An
/// edit of `uarch_abs` that no longer maps it back is a fault of that construction, so it is
/// an error and not a catch.
#[test]
fn a_wiring_that_does_not_map_the_witness_back_is_an_error() {
    let from = "s.r15, s.e1, s.e2, s.e0, s.sp, s.halted))";
    let at = DOCUMENT.find(from).expect("uarch_abs");
    let text = apply(
        DOCUMENT,
        &Edit {
            id: "x/0/abs".to_string(),
            operator: "abs",
            replace: vec![(
                at,
                at + from.len(),
                "s.r15, s.e2, s.e1, s.e0, s.sp, s.halted))".to_string(),
            )],
        },
    )
    .expect("applies");
    // `stack0` alone is not zero, so exchanging `e1` and `e2` shows. The ISA state is 120
    // bits, and `stack0` follows `pc`, `acc`, `cy` and the sixteen registers.
    let mut state = vec![false; 120];
    state[12 + 4 + 1 + 64] = true;
    let w = Witness {
        state,
        b1: 0,
        b2: 0,
        test: false,
        original: Vec::new(),
        edited: Vec::new(),
    };
    let got = warrant_machine::load::with_document(text.as_bytes(), |file, checked| {
        ClaimRefuter.refutes(file, checked, &w)
    })
    .expect("the edited document loads");
    assert!(
        got.as_ref()
            .is_err_and(|e| e.contains("does not map to itself")),
        "{got:?}"
    );
}

/// A miter too small for the unedited `step` is a harness error, not an outcome.
#[test]
fn a_miter_that_cannot_hold_the_original_step_is_an_error() {
    let budget = Budget {
        ands: 10,
        ..Budget::default()
    };
    assert!(judge_edit(DOCUMENT, edit("isa_halted/0/dual"), &engines(&[]), budget).is_err());
}

/// The catalogue on a document of its own: `!=` has a dual, and a model that is not reached
/// from the root has no edit.
#[test]
fn a_small_document_has_exactly_the_edits_of_its_root() {
    let doc = concat!(
        "warrant t v1 profile machine\n",
        "  model same(a: Bits<8>, b: Bits<8>) -> Bool = a != b\n",
        "  model other(a: Bits<8>) -> Bits<8> = a\n",
    );
    let got = edits(doc, "same").expect("catalogue");
    // The dual, and each parameter for the other.
    let ids: Vec<&str> = got.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["same/0/dual", "same/1/param", "same/2/param"]);
    let text = apply(doc, &got[0]).expect("applies");
    assert!(text.contains("((a) == (b))"), "{text}");
}

/// A witness that is not a state of the machine is an error of the harness, never a catch.
#[test]
fn a_refuter_given_a_malformed_witness_is_an_error() {
    let (cut, layout) = netlist();
    let net = NetlistRefuter { cut, layout };
    let empty = Witness {
        state: Vec::new(),
        b1: 0,
        b2: 0,
        test: false,
        original: Vec::new(),
        edited: Vec::new(),
    };
    both_refuse(&[&ClaimRefuter, &net], &empty);
}

fn both_refuse(refuters: &[&dyn Refuter], w: &Witness) {
    warrant_machine::load::with_document(DOCUMENT.as_bytes(), |file, checked| {
        for r in refuters {
            assert!(r.refutes(file, checked, w).is_err(), "{}", r.name());
        }
    })
    .expect("the document loads");
}
