//! Hostile *oracles*: implementations that lie, shout, or fail in every field.
//! The harness must report, bounded and sanitised, never panic.

mod common;
use common::Script;
use cpu_lockstep::state::FIELD_NAMES;
use cpu_lockstep::{run_lockstep, ArchState, Oracle, Verdict, FIELD_COUNT, HISTORY_DEPTH};

fn all_wrong() -> ArchState {
    ArchState {
        acc: 255,
        carry: true,
        regs: [255; 16],
        pc: u16::MAX,
        stack: [u16::MAX; 3],
        stack_ptr: 255,
        halted: true,
    }
}

#[test]
fn hostile_oracles_that_disagree_on_every_field_get_a_full_diff() {
    // `liar` differs from `honest` in all 25 compared fields at step 1.
    let mut honest = Script::new(
        "honest",
        Box::new(|_| Ok((0, "NOP".into(), ArchState::default()))),
    );
    let mut liar = Script::new(
        "liar",
        Box::new(|_| {
            let mut st = all_wrong();
            st.regs = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
            Ok((0x0FFF, "ZZZ".into(), st))
        }),
    );
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut honest, &mut liar], &[0], 10).unwrap()
    else {
        panic!()
    };
    assert_eq!(d.step, 1);
    assert_eq!(d.fields.len(), FIELD_COUNT, "every field reported");
    let names: Vec<&str> = d.fields.iter().map(|f| f.field.as_str()).collect();
    assert_eq!(names, FIELD_NAMES);
    // Two oracles, every field split 1-1: the tie goes to the first, so `liar` dissents.
    assert_eq!(d.disagreeing, ["liar"]);
    assert!(d.history.iter().all(|h| h.last.len() <= HISTORY_DEPTH));
}

#[test]
fn hostile_three_way_split_on_every_field_flags_both_minority_oracles() {
    let mk = |n: u8| {
        Script::new(
            "x",
            Box::new(move |_| {
                let st = ArchState {
                    acc: n,
                    regs: [n; 16],
                    stack: [u16::from(n); 3],
                    stack_ptr: n,
                    carry: n == 1,
                    ..ArchState::default()
                };
                Ok((u16::from(n), format!("OP{n}"), st))
            }),
        )
    };
    let (mut a, mut b, mut c) = (mk(0), mk(1), mk(2));
    b.name = "b".into();
    c.name = "c".into();
    a.name = "a".into();
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b, &mut c], &[0], 10).unwrap()
    else {
        panic!()
    };
    // No plurality exists on any field: first holder wins, the other two dissent.
    assert_eq!(d.disagreeing, ["b", "c"]);
}

#[test]
fn hostile_out_of_range_values_do_not_overflow_or_panic() {
    // Maximal values everywhere, identical in both oracles: they agree, no overflow.
    let mk = || Script::new("m", Box::new(|_| Ok((u16::MAX, "NOP".into(), all_wrong()))));
    let (mut a, mut b) = (mk(), mk());
    b.name = "n".into();
    // all_wrong() has halted = true so the run ends after one step.
    let Verdict::Agree(run) = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap() else {
        panic!()
    };
    assert_eq!(run.final_state.pc, u16::MAX);
    assert_eq!(run.final_state.acc, 255, "values are reported unmasked");
}

#[test]
fn hostile_mnemonic_with_control_characters_cannot_forge_report_lines() {
    let noisy = "NOP\u{1b}[2J\nFORGED divergence at step 0\r\n".repeat(1000);
    let mut a = Script::new(
        "a",
        Box::new(|_| Ok((0, "NOP".into(), ArchState::default()))),
    );
    let mut b = Script::new(
        "b",
        Box::new(move |_| {
            // acc = 1 forces a divergence so the report is rendered
            let st = ArchState {
                acc: 1,
                ..ArchState::default()
            };
            Ok((0, noisy.clone(), st))
        }),
    );
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap() else {
        panic!()
    };
    let text = d.to_string();
    assert!(
        !text.contains('\u{1b}'),
        "no escape characters reach the report"
    );
    assert!(!text.contains("\r"));
    // The mnemonic collapsed to its first token, capped at 8 characters, so the
    // 40 KB of noise did not reach the report; the whole report stays small.
    assert!(text.len() < 2000, "report is bounded, got {}", text.len());
    // The forged line cannot appear at the start of a line.
    assert!(!text.lines().any(|l| l.starts_with("FORGED")));
}

#[test]
fn hostile_one_megabyte_error_text_is_truncated_in_the_report() {
    let mut a = Script::halts_at("a", 2);
    let mut b = Script::new("b", Box::new(|_| Err("E".repeat(1 << 20))));
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap() else {
        panic!()
    };
    assert!(d.fields[0].values[1].len() < 200);
}

#[test]
fn hostile_one_megabyte_error_text_in_a_total_failure_is_truncated() {
    // Every oracle error text that reaches a LockstepError is sanitised and capped.
    let mk = |n: &str| Script::new(n, Box::new(|_| Err("E\n".repeat(1 << 19))));
    let (mut a, mut b) = (mk("a"), mk("b"));
    let e = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap_err();
    assert!(e.to_string().len() < 400, "{}", e.to_string().len());
    assert!(!e.to_string().contains('\n'));
    let mut a = Script::idle("a");
    let mut b = Script::idle("b");
    b.fail_load = true;
    let e = run_lockstep(&mut [&mut a, &mut b], &[0], 5).unwrap_err();
    assert!(e.to_string().len() < 400);
}

#[test]
fn hostile_eight_way_disagreement_stays_cheap() {
    // MAX_ORACLES oracles, every one different: the plurality scan is O(n^2) with n <= 8.
    let mut v: Vec<Script> = (0..8u8)
        .map(|n| {
            Script::new(
                "x",
                Box::new(move |_| {
                    let st = ArchState {
                        acc: n,
                        ..ArchState::default()
                    };
                    Ok((0, "NOP".into(), st))
                }),
            )
        })
        .collect();
    let mut refs: Vec<&mut dyn Oracle> = v.iter_mut().map(|s| s as &mut dyn Oracle).collect();
    let Verdict::Diverged(d) = run_lockstep(&mut refs, &[0], 10).unwrap() else {
        panic!()
    };
    assert_eq!(d.step, 1);
    assert_eq!(d.fields[0].values.len(), 8);
}

#[test]
fn hostile_oracle_names_are_sanitised_and_the_diff_is_still_produced() {
    // Oracle names come from the adapter, like its error text, so they pass the
    // same printable-ASCII whitelist before reaching any report row.
    let mut a = Script::halts_at("a\nforged\u{202E}\u{2028}", 2);
    let mut b = Script::idle("b");
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap() else {
        panic!()
    };
    let name = &d.history[0].oracle;
    assert!(name.starts_with("a forged"), "{name:?}");
    assert!(
        name.chars().all(|c| c == ' ' || c.is_ascii_graphic()),
        "{name:?}"
    );
    assert!(
        !d.to_string().contains("\nforged"),
        "the name cannot start a forged line"
    );
}

/// OBSERVED: the harness does not catch a panic raised inside an oracle; it
/// propagates to the caller.  Oracles are trusted code (adapters we write);
/// the untrusted inputs are the program bytes and the bounds.
#[test]
fn observed_a_panicking_oracle_panics_the_run() {
    let mut a = Script::new("a", Box::new(|_| panic!("oracle bug")));
    let mut b = Script::idle("b");
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_lockstep(&mut [&mut a as &mut dyn Oracle, &mut b], &[0], 5)
    }));
    assert!(r.is_err());
}

#[test]
fn hostile_unicode_format_characters_never_reach_a_report() {
    // A blacklist of control characters would pass these: right-to-left
    // override, line and paragraph separators, word joiner, zero-width space,
    // byte-order mark.  The sanitiser is a printable-ASCII whitelist.
    let nasty = "ok\u{202E}gnp.exe\u{2028}FORGED\u{2029}\u{2060}\u{200B}\u{FEFF}end";
    let mk = |n: &str| {
        let text = nasty.to_string();
        Script::new(n, Box::new(move |_| Err(text.clone())))
    };
    let (mut a, mut b) = (mk("a"), mk("b"));
    let e = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap_err();
    let text = e.to_string();
    assert!(text.contains("ok") && text.contains("end"), "{text}");
    for c in [
        '\u{202E}', '\u{2028}', '\u{2029}', '\u{2060}', '\u{200B}', '\u{FEFF}',
    ] {
        assert!(!text.contains(c), "{c:?} leaked into {text:?}");
    }
}
