use super::*;

const NONCE: &str = "n1";

fn line(kind: Kind, payload: &str) -> String {
    format!("{}\n", encode(NONCE, kind, payload))
}

#[test]
fn every_kind_round_trips_among_noise() {
    for kind in Kind::ALL {
        let text = format!("running 1 test\n{}trailing", line(kind, "héllo\n"));
        assert_eq!(
            scan(NONCE, text.as_bytes()),
            Scan::Record(kind, "héllo\n".into())
        );
    }
}

#[test]
fn absent_truncated_doubled_and_foreign_records_are_not_accepted() {
    let good = line(Kind::Ok, "x");
    assert_eq!(scan(NONCE, b""), Scan::Absent);
    assert_eq!(scan("other", good.as_bytes()), Scan::Absent);
    // Not at the start of a line.
    assert_eq!(scan(NONCE, format!("x{good}").as_bytes()), Scan::Absent);
    assert_eq!(scan(NONCE, good.trim_end().as_bytes()), Scan::Invalid);
    assert_eq!(scan(NONCE, good.repeat(2).as_bytes()), Scan::Invalid);
    for body in [
        "", "ok", "OK 78", "nope 78", "ok 7", "ok 7G", "ok 7A", "ok ff", "ok 78 78", "ok 78\r",
    ] {
        let bad = format!("{MARK} {NONCE} {body}\n");
        assert_eq!(scan(NONCE, bad.as_bytes()), Scan::Invalid, "{body:?}");
        // A good record beside a bad one does not rescue the run.
        let both = format!("{good}{bad}");
        assert_eq!(scan(NONCE, both.as_bytes()), Scan::Invalid, "{body:?}");
    }
}

#[test]
fn oversized_results_are_refused_and_diagnostics_are_cut() {
    let limit = "a".repeat(MAX_PAYLOAD);
    assert_eq!(
        scan(NONCE, line(Kind::Ok, &limit).as_bytes()),
        Scan::Record(Kind::Ok, limit.clone())
    );
    let over = limit + "a";
    for kind in [Kind::Ok, Kind::Err] {
        assert_eq!(
            scan(NONCE, line(kind, &over).as_bytes()),
            Scan::Record(Kind::TooBig, String::new())
        );
    }
    // A forged over-long payload is invalid, not buffered and accepted.
    let forged = format!("{MARK} {NONCE} ok {}\n", "61".repeat(MAX_PAYLOAD + 1));
    assert_eq!(scan(NONCE, forged.as_bytes()), Scan::Invalid);
    // Multi-byte characters are never split.
    let long = "é".repeat(MAX_PANIC_MESSAGE);
    let Scan::Record(Kind::Panic, message) = scan(NONCE, line(Kind::Panic, &long).as_bytes())
    else {
        panic!("no panic record");
    };
    assert!(message.len() <= MAX_PANIC_MESSAGE);
    assert!(message.starts_with('é') && message.ends_with("...[cut]"));
}

/// The table of [`classify`], checked over its whole finite domain: every
/// ending, both booleans for each flag, and every record state.
#[test]
fn classification_is_exhaustive() {
    let ends = [
        Termination::Code(0),
        Termination::Code(1),
        Termination::Code(101),
        Termination::Signal(6),
        Termination::Signal(9),
        Termination::Unknown,
    ];
    let mut scans = vec![Scan::Absent, Scan::Invalid];
    scans.extend(Kind::ALL.map(|k| Scan::Record(k, "p".into())));
    let mut rows = 0;
    for end in ends {
        for timed_out in [false, true] {
            for flooded in [false, true] {
                for read_failed in [false, true] {
                    for scan in &scans {
                        let got = classify(Observed {
                            end,
                            timed_out,
                            flooded,
                            read_failed,
                            scan: scan.clone(),
                        });
                        let abort = |reason| Outcome::Aborted(Abort { end, reason });
                        let clean = !timed_out
                            && !flooded
                            && !read_failed
                            && end == Termination::Code(0);
                        let want = if timed_out {
                            Outcome::TimedOut
                        } else if flooded {
                            abort(AbortReason::OutputFlood)
                        } else if end != Termination::Code(0) {
                            abort(AbortReason::Died)
                        } else if read_failed {
                            abort(AbortReason::ReadFailed)
                        } else {
                            match scan {
                                Scan::Absent => abort(AbortReason::NoRecord),
                                Scan::Invalid => abort(AbortReason::BadRecord),
                                Scan::Record(Kind::Ok, p) => Outcome::Ok(p.clone()),
                                Scan::Record(Kind::Err, p) => Outcome::TypedErr(p.clone()),
                                Scan::Record(Kind::Panic, p) => Outcome::Panicked(p.clone()),
                                Scan::Record(Kind::Launch, p) => {
                                    Outcome::LaunchFailed(p.clone())
                                }
                                Scan::Record(Kind::TooBig, _) => {
                                    abort(AbortReason::ResultTooBig)
                                }
                            }
                        };
                        // The headline guarantee, stated on its own.
                        if matches!(got, Outcome::Ok(_) | Outcome::TypedErr(_)) {
                            assert!(clean, "a verdict from an unclean run");
                        }
                        assert_eq!(got, want);
                        rows += 1;
                    }
                }
            }
        }
    }
    assert_eq!(rows, 6 * 2 * 2 * 2 * 7);
}
