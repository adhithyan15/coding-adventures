//! Receipts (VER18 8.2, 8.3, 8.6), determinism (3.7) and the frozen budget (11.1).

mod common;
use common::*;
use hw_proof::labels::*;
use hw_proof::receipt::{Collapsed, ControlKind, Method, Row, RowVerdict};
use hw_proof::{rung_of, Claim, Code, Failure, Job, Limits, Rung};

struct World {
    adder: hnl_flat::FlatNetlist,
    aspec: AdderSpec,
    env: CinZero,
}

fn world() -> World {
    World {
        adder: adder(4),
        aspec: AdderSpec { w: 4, bug: false },
        env: CinZero,
    }
}

fn jobs(w: &World) -> Vec<Job<'_>> {
    vec![
        Job {
            claim: Claim::comb("gate/chip1/adder", "adder spec v1", &w.aspec)
                .with_native(adder_native(w.aspec.w)),
            net: &w.adder,
        },
        Job {
            claim: Claim::comb("gate/chip1/adder-cin0", "adder spec v1, cin 0", &w.aspec)
                .with_env("gate/chip1/env/cin0", &w.env),
            net: &w.adder,
        },
    ]
}

#[test]
fn gen_then_check_round_trips_byte_for_byte_and_is_deterministic() {
    let w = world();
    let limits = Limits::default();
    let a = gen("chip1", &limits, &jobs(&w)).unwrap();
    let b = gen("chip1", &limits, &jobs(&w)).unwrap();
    assert_eq!(a.text, b.text, "the same inputs give the same bytes");
    assert_eq!(a.reports.len(), 2);
    let c = check("chip1", &limits, &jobs(&w), &a.text).expect("check accepts its own output");
    assert_eq!(c.text, a.text);
    // Shape: header, four rows (two obligations per claim), end.
    let lines: Vec<&str> = a.text.lines().collect();
    assert_eq!(lines[0], "hw-proof 1");
    assert_eq!(lines[1], "chip chip1");
    assert_eq!(
        lines[2],
        "budget route conflicts 50000 check-work 2147483648"
    );
    assert_eq!(lines[3], "enum-bits 30");
    assert_eq!(lines.len(), 4 + 4 + 1);
    assert_eq!(*lines.last().unwrap(), "end");
    assert!(a.text.ends_with("end\n") && a.text.is_ascii());
    // Every row is one line with the fields in the order of 8.2.
    for l in &lines[4..8] {
        let t: Vec<&str> = l.split(' ').collect();
        let keys: Vec<&str> = t.iter().step_by(2).copied().collect();
        assert_eq!(
            keys,
            [
                "claim",
                "netlist",
                "module",
                "module-sha",
                "method",
                "k",
                "domain",
                "cases",
                "and",
                "vars",
                "clauses",
                "cnf",
                "spec",
                "abs",
                "iface",
                "inv",
                "reset",
                "env",
                "verdict",
                "collapsed",
                "control",
                "control-index",
                "conj-controls",
                "witness",
                "diff-start",
                "label"
            ]
        );
    }
}

#[test]
fn the_receipt_has_no_solver_dependent_field() {
    let w = world();
    let g = gen("chip1", &Limits::default(), &jobs(&w)).unwrap();
    let ev = &g.reports[0].uncommitted.evidence;
    // Conflicts, check_work and the certificate id are gated and printed, never committed.
    assert!(!g.text.contains(&ev.certificate));
    assert!(!g.text.contains("conflicts 103"));
    assert!(!g.text.contains("check_work"));
}

#[test]
fn a_tampered_receipt_byte_fails_check_with_hw09_naming_the_line() {
    let w = world();
    let limits = Limits::default();
    let text = gen("chip1", &limits, &jobs(&w)).unwrap().text;
    // Tamper every 37th byte (a spread over header, digests, counts, labels).
    let bytes = text.as_bytes();
    let mut tried = 0;
    for pos in (0..bytes.len()).step_by(37) {
        let mut t = bytes.to_vec();
        t[pos] = if t[pos] == b'x' { b'y' } else { b'x' };
        let t = String::from_utf8(t).unwrap();
        let e = check("chip1", &limits, &jobs(&w), &t).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw09), "byte {pos}: {e}");
        assert!(e.to_string().contains("stale"));
        tried += 1;
    }
    assert!(tried > 10);
    // A control character in a line is echoed as `?`, never raw.
    let t = text.replacen("claim ", "claim \u{1}", 1);
    let e = check("chip1", &limits, &jobs(&w), &t).unwrap_err();
    assert!(!e.to_string().contains('\u{1}'), "{e}");
    // Structural tampering: dropped `end`, truncation, an extra row, empty and no trailing newline.
    for t in [
        text.replace("end\n", ""),
        text[..text.len() / 2].to_string(),
        format!("{text}claim extra\n"),
        String::new(),
        text.trim_end().to_string(),
        text.replace("verdict unsat", "verdict enumerated-equal"),
        text.replacen("control-index 0", "control-index 1", 1),
    ] {
        assert_eq!(
            check("chip1", &limits, &jobs(&w), &t).unwrap_err().code(),
            Some(Code::Hw09)
        );
    }
}

#[test]
fn check_regenerates_it_never_reads_a_status_from_the_file() {
    // Hand `check` a receipt whose rows are valid but for a DIFFERENT design. The stored
    // `verdict unsat` is not believed: the netlist digest and counts differ, so it is stale.
    let w = world();
    let limits = Limits::default();
    let other = World {
        adder: adder(3),
        aspec: AdderSpec { w: 3, bug: false },
        ..world()
    };
    let old = gen("chip1", &limits, &jobs(&other)).unwrap().text;
    assert_eq!(
        check("chip1", &limits, &jobs(&w), &old).unwrap_err().code(),
        Some(Code::Hw09)
    );
    // And a design that no longer passes its gates is not "current" whatever the file says.
    let broken = World {
        aspec: AdderSpec { w: 4, bug: true },
        ..world()
    };
    let good = gen("chip1", &limits, &jobs(&w)).unwrap().text;
    let e = check("chip1", &limits, &jobs(&broken), &good).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03));
}

#[test]
fn editing_the_specification_source_regenerates_the_row() {
    let w = world();
    let limits = Limits::default();
    let one = |src: &str| {
        let jobs = vec![Job {
            claim: Claim::comb("gate/chip1/adder", src, &w.aspec),
            net: &w.adder,
        }];
        gen("chip1", &limits, &jobs).unwrap().text
    };
    assert_ne!(one("v1"), one("v2"), "the spec digest is part of the row");
    assert_eq!(one("v1"), one("v1"));
}

#[test]
fn the_same_inputs_give_the_same_cnf_digest() {
    let w = world();
    let digest = || {
        let jobs = vec![Job {
            claim: Claim::comb("gate/chip1/adder", "s", &w.aspec),
            net: &w.adder,
        }];
        let g = gen("chip1", &Limits::default(), &jobs).unwrap();
        g.reports[0].rows[0].cnf.clone().unwrap()
    };
    assert_eq!(digest(), digest());
    assert_eq!(digest().len(), 64);
}

#[test]
fn free_text_cannot_forge_a_row_or_a_field() {
    let w = world();
    let limits = Limits::default();
    let one = |id: &str| {
        let jobs = vec![Job {
            claim: Claim::comb(id, "s", &w.aspec),
            net: &w.adder,
        }];
        gen("chip1", &limits, &jobs)
    };
    for bad in [
        "gate/chip1/a b",
        "gate/chip1/a\nclaim forged",
        "gate/chip1/",
        "gate/other/adder",
        "adder",
        "gate/chip1/\u{e9}",
        &format!("gate/chip1/{}", "x".repeat(300)),
    ] {
        assert_eq!(one(bad).unwrap_err().code(), Some(Code::Hw10), "{bad:?}");
    }
    assert!(one("gate/chip1/ok-1_2.3").is_ok());
    for chip in ["", "Chip", "a b", "a\nb", "-a", &"c".repeat(65)] {
        let e = gen(chip, &limits, &[]).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{chip:?}");
    }
    // A good chip name with no claim is still refused (an empty receipt says nothing).
    assert_eq!(
        gen("a-b_9", &limits, &[]).unwrap_err().code(),
        Some(Code::Hw10)
    );
    // Duplicate row ids are refused.
    let jobs = vec![
        Job {
            claim: Claim::comb("gate/chip1/adder", "s", &w.aspec),
            net: &w.adder,
        },
        Job {
            claim: Claim::comb("gate/chip1/adder", "s", &w.aspec),
            net: &w.adder,
        },
    ];
    assert_eq!(
        gen("chip1", &limits, &jobs).unwrap_err().code(),
        Some(Code::Hw10)
    );
}

#[test]
fn a_hostile_module_or_constraint_id_is_refused_when_rendering() {
    let w = world();
    let g = gen("chip1", &Limits::default(), &jobs(&w)).unwrap();
    let base: Row = g.reports[0].rows[0].clone();
    assert!(base.render().is_ok());
    for bad in ["", "a b", "a\nb", &"m".repeat(257)] {
        let mut r = base.clone();
        r.module = bad.to_string();
        assert_eq!(r.render().unwrap_err().code(), Some(Code::Hw10), "{bad:?}");
        for field in 0..4 {
            let mut r = base.clone();
            match field {
                0 => r.inv = Some(bad.to_string()),
                1 => r.reset = Some(bad.to_string()),
                2 => r.env = Some(bad.to_string()),
                _ => r.domain = bad.to_string(),
            }
            assert_eq!(
                r.render().unwrap_err().code(),
                Some(Code::Hw10),
                "{bad:?} {field}"
            );
        }
    }
}

#[test]
fn a_reduced_budget_is_printed_as_reduced_and_a_raised_one_is_refused() {
    let w = world();
    let jobs = vec![Job {
        claim: Claim::comb("gate/chip1/adder", "s", &w.aspec),
        net: &w.adder,
    }];
    let small = Limits {
        enum_bits: 8,
        max_conflicts: 40_000,
        ..Limits::default()
    };
    let t = gen("chip1", &small, &jobs).unwrap().text;
    assert!(t.contains("budget reduced conflicts 40000 check-work 2147483648\nenum-bits 8\n"));
    assert!(!t.contains("/exhaustive"), "9 bits are above enum-bits 8");
    for raised in [
        Limits {
            max_conflicts: 50_001,
            ..Limits::default()
        },
        Limits {
            max_check_work: (1 << 31) + 1,
            ..Limits::default()
        },
        Limits {
            enum_bits: 31,
            ..Limits::default()
        },
        Limits {
            max_ands: (1 << 22) + 1,
            ..Limits::default()
        },
        Limits {
            max_candidates: 257,
            ..Limits::default()
        },
    ] {
        assert_eq!(raised.validate().unwrap_err().code(), Some(Code::Hw01));
        assert_eq!(
            gen("chip1", &raised, &jobs).unwrap_err().code(),
            Some(Code::Hw01)
        );
        assert_eq!(
            check("chip1", &raised, &jobs, "").unwrap_err().code(),
            Some(Code::Hw01)
        );
    }
    assert_eq!(Limits::ROUTE.class(), "route");
    // Either number below the route budget's makes the class `reduced`.
    for reduced in [
        Limits {
            max_conflicts: 10,
            ..Limits::ROUTE
        },
        Limits {
            max_check_work: 10,
            ..Limits::ROUTE
        },
    ] {
        assert_eq!(reduced.class(), "reduced");
    }
    assert_eq!(Limits::default(), Limits::ROUTE);
}

#[test]
fn the_route_budget_is_the_one_ver18_section_11_1_states() {
    // The pattern of vos-model-sat's `route_budget_is_the_one_vos30_states`: read the spec text
    // and fail if either frozen number differs from the constants.
    let spec = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../specs/VER18-hardware-proofs.md"
    ))
    .expect("the VER18 text is in the repository");
    let start = spec.find("### 11.1 Default budgets").expect("section 11.1");
    let rest = &spec[start + 4..];
    let section = &rest[..rest.find("\n### ").unwrap_or(rest.len())];
    let count = |needle: &str| section.matches(needle).count();
    assert_eq!(count("**50,000 conflicts**"), 1);
    assert_eq!(count("`check_work` at most 2^31"), 1);
    assert_eq!(hw_proof::limits::ROUTE_MAX_CONFLICTS, 50_000);
    assert_eq!(hw_proof::limits::ROUTE_MAX_CHECK_WORK, 1u64 << 31);
    assert_eq!(
        drat_check::DEFAULT_MAX_WORK,
        1u64 << 32,
        "the checker's default is twice the budget"
    );
    assert!(section.contains("`max_vars = 2^20`"));
    assert_eq!(drat_check::DEFAULT_MAX_VARS, 1 << 20);
    assert_eq!(hw_proof::limits::MAX_ENUM_BITS, 30);
}

// ------------------------------------------------------------------ labels --

#[test]
fn the_labels_are_exact() {
    assert_eq!(
        LABEL_ENUM_FULL,
        "block, exhaustive over the full input domain; specification checked against a native function"
    );
    assert_eq!(
        LABEL_ENUM_RESTRICTED,
        "block, exhaustive over a restricted domain; not a claim about all states"
    );
    assert_eq!(
        LABEL_SAT_DRAT,
        "SAT-miter, DRAT certificate checked by drat-check; assumes the encoder and the checker"
    );
    assert_eq!(
        label_sat_collapsed(CollapseReason::PropagationOnly),
        "SAT-miter, DRAT certificate checked by drat-check; assumes the encoder and the checker; collapsed (propagation-only)"
    );
    assert_eq!(
        LABEL_INDUCTION,
        "inductive invariant, DRAT certificates checked by drat-check; assumes the encoder and the checker"
    );
    assert_eq!(
        label_bmc(5),
        "bounded model check to 5 clocks after reset, DRAT certificate checked by drat-check"
    );
    assert!(LABEL_REFINE_OBS.starts_with(
        "step refinement of the netlist to the ISA model including memory-port observations"
    ));
    assert!(LABEL_REFINE_NO_OBS.starts_with("correct given supplied bytes: next state only"));
    assert_eq!(label_token("a b c"), "a_b_c");
    assert_eq!(CollapseReason::ConstantFold.as_str(), "constant-fold");
}

fn all_labels() -> Vec<String> {
    let mut v: Vec<String> = [
        LABEL_ENUM_FULL,
        LABEL_ENUM_RESTRICTED,
        LABEL_SAT_DRAT,
        LABEL_INDUCTION,
        LABEL_REFINE_OBS,
        LABEL_REFINE_WRAPPED,
        LABEL_REFINE_NO_OBS,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.push(label_bmc(7));
    v.push(label_sat_collapsed(CollapseReason::ConstantFold));
    v.push(label_sat_collapsed(CollapseReason::PropagationOnly));
    v
}

#[test]
fn no_label_message_or_receipt_uses_a_forbidden_word() {
    assert_eq!(FORBIDDEN_WORDS.len(), 7);
    for l in all_labels() {
        assert_eq!(forbidden_word_in(&l), None, "{l}");
        assert_eq!(forbidden_word_in(&label_token(&l)), None);
    }
    // The detector itself works, case-insensitively, including the multi-word entries.
    for bad in [
        "PROVED",
        "was Verified",
        "shipped",
        "certified-correct",
        "a proof of correctness",
        "silicon",
        "fabricated",
    ] {
        assert!(forbidden_word_in(bad).is_some(), "{bad}");
    }
    // Every human message this crate can build.
    for c in Code::ALL {
        assert_eq!(forbidden_word_in(c.meaning()), None, "{c}");
    }
    let cex = Failure::Counterexample(Box::new(hw_proof::Counterexample {
        claim: "gate/x/y".into(),
        i: vec![true; 100],
        s: vec![false],
        groups: vec!["sum".into()],
    }));
    let msgs = [
        cex.to_string(),
        Failure::finding(Code::Hw05, "no verdict").to_string(),
        Failure::Internal("bug".into()).to_string(),
    ];
    for m in &msgs {
        assert_eq!(forbidden_word_in(m), None, "{m}");
    }
    assert!(
        msgs[0].contains("..."),
        "a wide counterexample is truncated in a message"
    );
    // And the real receipts and findings of full runs.
    let w = world();
    let g = gen("chip1", &Limits::default(), &jobs(&w)).unwrap();
    assert_eq!(forbidden_word_in(&g.text), None);
    for e in [
        gen(
            "chip1",
            &Limits {
                max_conflicts: 0,
                ..Limits::default()
            },
            &jobs(&w),
        )
        .unwrap_err(),
        gen("Bad", &Limits::default(), &[]).unwrap_err(),
    ] {
        assert_eq!(forbidden_word_in(&e.to_string()), None, "{e}");
    }
    // The source of this crate says it too: grep the label constants' file.
    let src =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/labels.rs")).unwrap();
    let consts: String = src
        .lines()
        .filter(|l| l.contains("pub const LABEL_"))
        .collect();
    assert_eq!(forbidden_word_in(&consts), None);
}

#[test]
fn the_rung_is_never_higher_than_checked_or_exhaustive() {
    let w = world();
    let g = gen("chip1", &Limits::default(), &jobs(&w)).unwrap();
    let rungs: Vec<Rung> = g
        .reports
        .iter()
        .flat_map(|r| r.rows.iter().map(rung_of))
        .collect();
    assert_eq!(
        rungs,
        vec![Rung::Checked, Rung::Exhaustive, Rung::Checked, Rung::Tested],
        "sat-drat is checked, a full enumeration exhaustive, a restricted one tested"
    );
    // `Rung` has no variant above `Checked`: exhaustive match, no wildcard, so adding a
    // `Proved` variant is a compile error here.
    for r in rungs {
        match r {
            Rung::Tested | Rung::Bounded(_) | Rung::Exhaustive | Rung::Checked => {}
        }
    }
    // A hand-made row cannot be promoted: the rung is a function of method and domain only.
    let mut row = g.reports[0].rows[1].clone();
    assert_eq!(rung_of(&row), Rung::Exhaustive);
    row.domain = "restricted:x".to_string();
    assert_eq!(rung_of(&row), Rung::Tested);
    row.method = Method::SatDrat;
    assert_eq!(rung_of(&row), Rung::Checked);
    // Field enums are exhaustive too: a SAT or unknown result has no row variant.
    match row.verdict {
        RowVerdict::Unsat | RowVerdict::EnumeratedEqual => {}
    }
    let _ = (Collapsed::No, ControlKind::Sat);
}
