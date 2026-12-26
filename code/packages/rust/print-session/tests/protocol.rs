//! The reply sequences of a QL-800, one scenario each.

mod common;

use common::*;
use device_link::fake::{LinkEffect, LinkOp, MemoryConnector, MemoryLink};
use device_link::*;
use mono_clock::{SimClock, Wait};
use printer_dialect::testing::{DialectEffect, DialectOp, FaultyDialect};
use printer_model::testing::JobFault;
use printer_model::*;

fn printer(clock: &SimClock) -> ScriptedQl {
    ScriptedQl::new(clock, Plan::new())
}

/// Runs one job against a printer with one scripted condition.
fn with(op: PrinterOp, effect: PrinterEffect) -> (Result<Option<JobOutcome>, StartError>, u32) {
    let clock = SimClock::new();
    let mut p = printer(&clock);
    p.faults.queue(op, effect);
    let mut s = session(p, &clock);
    let outcome = run(&mut s, &mut job(1), &ticket(1));
    (outcome, s.link().printed)
}

#[test]
fn printing_completed_receiving_is_printed() {
    let clock = SimClock::new();
    let mut s = session(printer(&clock), &clock);
    assert_eq!(
        run(&mut s, &mut job(1), &ticket(1)),
        Ok(Some(JobOutcome::Printed))
    );
    let p = s.link();
    assert_eq!((p.printed, p.completions, p.queries), (1, 1, 1));
    // The query, then exactly the encoder's job.
    let wire = p.link.written();
    assert_eq!(&wire[400..405], &[0x1B, 0x40, 0x1B, 0x69, 0x53]);
    assert_eq!(&wire[QUERY_BYTES..], &canonical(1)[..]);
    assert_eq!(s.last_job().unwrap().pages_completed, 1);
    let mut pages = 0;
    s.drain_events(&mut |e| pages += u32::from(matches!(e, DeviceSignal::PageDone { .. })));
    assert_eq!(pages, 1);
}

#[test]
fn pages_and_copies_are_each_confirmed() {
    let clock = SimClock::new();
    let mut s = session(printer(&clock), &clock);
    assert_eq!(
        run(&mut s, &mut job(2), &ticket(3)),
        Ok(Some(JobOutcome::Printed))
    );
    assert_eq!(s.link().printed, 6);
    assert_eq!(s.link().lines, 6 * 200);
    assert!(!s.link().queried_while_printing);
    // A second job on the same session.
    assert_eq!(
        run(&mut s, &mut job(1), &ticket(1)),
        Ok(Some(JobOutcome::Printed))
    );
    assert_eq!(s.link().printed, 7);
}

#[test]
fn cover_open_then_no_media_then_ready() {
    let clock = SimClock::new();
    let mut p = printer(&clock);
    p.errors = COVER_OPEN;
    let mut s = session(p, &clock);
    for reason in [ReasonKind::CoverOpen, ReasonKind::MediaEmpty] {
        let e = run(&mut s, &mut job(1), &ticket(1)).unwrap_err();
        assert_eq!(e.kind, FailureKind::NotReady);
        assert!(!e.effect_started);
        assert!(e.status.unwrap().reasons.severity(reason).is_some());
        assert!(!s.link().job_started);
        // The user closes the cover, finds no roll, loads one.
        // (Rebuild the session over the same kind of printer.)
        let mut next = printer(&clock);
        next.errors = if reason == ReasonKind::CoverOpen {
            NO_MEDIA
        } else {
            0
        };
        next.width_mm = if next.errors == 0 { 62 } else { 0 };
        s = session(next, &clock);
    }
    assert_eq!(
        run(&mut s, &mut job(1), &ticket(1)),
        Ok(Some(JobOutcome::Printed))
    );
}

#[test]
fn a_wrong_or_unknown_tape_is_refused() {
    for width in [29, 0] {
        let clock = SimClock::new();
        let mut p = printer(&clock);
        p.width_mm = width;
        let mut s = session(p, &clock);
        let mut t = ticket(1);
        t.media = print_media::MediaRequest::Size {
            width: print_media::Hmm(6200),
            length: None,
        };
        let e = run(&mut s, &mut job(1), &t).unwrap_err();
        assert_eq!(e.kind, FailureKind::WrongMedia, "{width}");
        assert!(!s.link().job_started);
    }
}

#[test]
fn what_each_reply_fault_means() {
    use JobOutcome::{InDoubt, Printed};
    let cases = [
        (PrinterEffect::Cooling, Printed),
        (PrinterEffect::DropReady, Printed),
        (PrinterEffect::DropCompleted, InDoubt(Doubt::NoCompletion)),
        (PrinterEffect::Silent, InDoubt(Doubt::NoCompletion)),
        (PrinterEffect::DuplicateCompleted, InDoubt(Doubt::BadStatus)),
        (PrinterEffect::Garbage, InDoubt(Doubt::BadStatus)),
        (PrinterEffect::TurnedOff, InDoubt(Doubt::TurnedOff)),
        (
            PrinterEffect::PowerOff,
            InDoubt(Doubt::Read(LinkError::Disconnected)),
        ),
    ];
    for (effect, want) in cases {
        let (got, printed) = with(PrinterOp::Page, effect);
        assert_eq!(got, Ok(Some(want)), "{effect:?}");
        assert!(printed <= 1);
    }
    let (got, printed) = with(PrinterOp::Page, PrinterEffect::Error(COVER_OPEN));
    let Ok(Some(JobOutcome::Failed(f))) = got else {
        panic!("not Failed: {got:?}");
    };
    assert_eq!(f.kind, FailureKind::ReportedByDevice);
    assert!(f.effect_started && printed == 0);
    for effect in [
        PrinterEffect::Silent,
        PrinterEffect::Garbage,
        PrinterEffect::PowerOff,
    ] {
        let (got, printed) = with(PrinterOp::Query, effect);
        assert_eq!(
            got.unwrap_err().kind,
            FailureKind::Unreachable,
            "{effect:?}"
        );
        assert_eq!(printed, 0);
    }
}

#[test]
fn a_write_only_link_can_only_say_sent() {
    let clock = SimClock::new();
    let link = MemoryLink::new(clock.clone(), properties(Direction::WriteOnly), Plan::new());
    let mut s = session(ScriptedQl::over(link), &clock);
    let mut t = ticket(1);
    // With nothing to read, the medium must be named; it is not checked.
    t.media = print_media::MediaRequest::Size {
        width: print_media::Hmm(6200),
        length: None,
    };
    assert_eq!(run(&mut s, &mut job(1), &t), Ok(Some(JobOutcome::Sent)));
    assert_eq!(s.status(Wait::NoWait), Err(DeviceError::Unsupported));
    assert_eq!(s.link().queries, 0);
}

#[test]
fn power_cycle_re_enumerates_and_never_resumes() {
    let clock = SimClock::new();
    let c = clock.clone();
    let mut first = true;
    let mut connector = MemoryConnector::new(clock.clone(), Plan::new(), move |_| {
        let mut plan = Plan::new();
        if std::mem::take(&mut first) {
            // Writes: the query, then the job's first chunk, then the second.
            plan.queue_after(LinkOp::Write, 2, LinkEffect::Disconnect { after: 100 });
        }
        MemoryLink::new(c.clone(), properties(Direction::Bidirectional), plan)
    });
    let link = connector.connect(Wait::NoWait).unwrap();
    let mut s = session(ScriptedQl::over(link), &clock);
    let mut j = job(1);
    let got = run(&mut s, &mut j, &ticket(1));
    assert!(matches!(
        got,
        Ok(Some(JobOutcome::InDoubt(Doubt::Write {
            error: LinkError::Disconnected,
            progress: Progress::AtLeast(100),
        })))
    ));
    let wire = s.link().link.written().len();
    let again = run(&mut s, &mut j, &ticket(1)).unwrap_err();
    assert_eq!(again.kind, FailureKind::PreviousJobInDoubt);
    assert_eq!(s.link().link.written().len(), wire, "no I/O while in doubt");
    // The device comes back as a new connection.
    let link = connector.connect(Wait::NoWait).unwrap();
    assert_eq!(link.properties().epoch, 2);
    let mut s = session(ScriptedQl::over(link), &clock);
    assert_eq!(
        run(&mut s, &mut job(1), &ticket(1)),
        Ok(Some(JobOutcome::Printed))
    );
    assert_eq!(&s.link().link.written()[QUERY_BYTES..], &canonical(1)[..]);
}

#[test]
fn cancel_status_and_limit() {
    let clock = SimClock::new();
    let mut s = session(printer(&clock), &clock);
    let mut j = job(1);
    assert_eq!(s.cancel(), Ok(CancelOutcome::NoJob));
    assert!(s.status(Wait::NoWait).unwrap().is_ready());
    s.start(&mut j, &ticket(1), Wait::NoWait).unwrap();
    assert_eq!(s.status(Wait::NoWait), Err(DeviceError::Busy));
    let e = s.start(&mut j, &ticket(1), Wait::NoWait).unwrap_err();
    assert_eq!(e.kind, FailureKind::NotReady);
    assert_eq!(s.cancel(), Ok(CancelOutcome::Cancelled));
    assert_eq!(s.step(&mut j, Wait::NoWait), Step::Idle);
    assert!(!s.link().job_started);

    s.start(&mut j, &ticket(1), Wait::NoWait).unwrap();
    assert_eq!(s.step(&mut j, Wait::NoWait), Step::Working);
    assert_eq!(s.cancel(), Ok(CancelOutcome::TooLate));
    let tag = JobTag::new("job-1").unwrap();
    assert_eq!(s.reconcile(&tag, Wait::NoWait), Ok(Reconcile::Unknown));

    let mut s = session(printer(&clock), &clock);
    let e = s
        .start(
            &mut j,
            &ticket(1),
            Wait::after(&clock, core::time::Duration::ZERO),
        )
        .unwrap_err();
    assert_eq!(e.kind, FailureKind::DeadlinePassed);
    let limit = Wait::after(&clock, core::time::Duration::from_secs(1));
    s.start(&mut j, &ticket(1), limit).unwrap();
    clock.advance(core::time::Duration::from_secs(2));
    let Step::Finished(JobOutcome::Failed(f)) = s.step(&mut j, Wait::NoWait) else {
        panic!("expected a clean failure");
    };
    assert_eq!(f.kind, FailureKind::DeadlinePassed);
    assert!(s.close().is_ok());
}

/// The job source failing at each of its openings: preflight, dry run, send.
#[test]
fn job_source_faults() {
    let faults = [
        JobFault::OpenFails,
        JobFault::RowFails { row: 5 },
        JobFault::EndsEarly { row: 5 },
        JobFault::SpecChanges,
    ];
    for fault in faults {
        for skip in 0..3 {
            let clock = SimClock::new();
            let mut s = session(printer(&clock), &clock);
            let mut j = job(1);
            j.fail_opening(skip, fault);
            let got = run(&mut s, &mut j, &ticket(1));
            match got {
                // The first opening only asks for the shape.
                Ok(Some(JobOutcome::Printed)) => {
                    assert!(
                        skip == 0 && fault != JobFault::OpenFails,
                        "{fault:?} {skip}"
                    )
                }
                Err(e) => assert_eq!(e.kind, FailureKind::JobSource, "{fault:?} {skip}"),
                Ok(Some(JobOutcome::Failed(f))) => assert!(!f.effect_started),
                Ok(Some(JobOutcome::InDoubt(Doubt::JobSource | Doubt::Encoder))) => {}
                other => panic!("{fault:?} {skip}: {other:?}"),
            }
            assert!(s.link().printed <= 1);
            // Recovery.
            s.acknowledge_in_doubt();
            let mut fresh = session(printer(&clock), &clock);
            assert_eq!(
                run(&mut fresh, &mut j, &ticket(1)),
                Ok(Some(JobOutcome::Printed))
            );
        }
    }
}

/// An encoder that fails or lies, at each call: the validator gate and the
/// dry run.
#[test]
fn encoder_faults_are_caught() {
    let effects = [
        DialectEffect::Source,
        DialectEffect::SpecChanged,
        DialectEffect::Corrupt { at: 0 },
        DialectEffect::Truncate,
    ];
    for effect in effects {
        for skip in 0..24 {
            let clock = SimClock::new();
            let mut plan = fault_plan::FaultPlan::new();
            plan.queue_after(DialectOp::Encode, skip, effect);
            let mut s = print_session::Session::new(
                FaultyDialect::new(
                    brother_ql_raster::Ql800::new(brother_ql_raster::ModelLimits::QL_800),
                    plan,
                ),
                printer(&clock),
                identity(),
                clock.clone(),
                clock.clone(),
                brother_ql_raster::QlGate {
                    model: brother_ql_raster::ModelLimits::QL_800,
                },
                config(),
            )
            .unwrap();
            let got = run(&mut s, &mut job(2), &ticket(1));
            let printed = s.link().printed;
            match got {
                // The fault landed after the last call, or changed nothing
                // that the job rules can see (a dot inside the print area).
                Ok(Some(JobOutcome::Printed)) => assert_eq!(printed, 2),
                Err(e) => {
                    assert!(
                        !e.effect_started && !s.link().job_started,
                        "{effect:?} {skip}"
                    )
                }
                Ok(Some(JobOutcome::Failed(f))) => {
                    assert!(!f.effect_started, "{effect:?} {skip}");
                    assert_eq!(printed, 0);
                }
                Ok(Some(JobOutcome::InDoubt(_))) => assert!(printed <= 2),
                other => panic!("{effect:?} {skip}: {other:?}"),
            }
        }
    }
}
