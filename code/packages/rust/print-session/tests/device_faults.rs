//! The device faults a person meets, on two unrelated printer languages:
//! cover open, media out, the cable pulled mid-job, no reply and a garbage
//! reply. Each is injected, ends in a typed and visible outcome, never causes
//! a second print by itself, and is recovered from.

mod common;
mod toy_printer;

use common::{job, run, session, ticket, PrinterEffect, PrinterOp, ScriptedQl};
use device_link::{Direction, LinkError};
use mono_clock::{SimClock, Wait};
use printer_dialect::testing::toy::{COVER_OPEN, MEDIA_OUT, TOY_WIDTH_MM};
use printer_model::*;
use toy_printer::{Page, Query, ToyPrinter};

/// After an in-doubt or reported failure: nothing is written by itself, a new
/// job is refused without a byte, and acknowledging sends nothing either.
fn stays_silent(device: &mut dyn PrintDevice, written: &dyn Fn(&dyn PrintDevice) -> usize) {
    let before = written(device);
    assert!(device.needs_acknowledgement());
    for _ in 0..20 {
        assert_eq!(device.step(&mut job(1), Wait::NoWait), Step::Idle);
    }
    assert_eq!(
        run(device, &mut job(1), &ticket(1)).map_err(|e| e.kind),
        Err(FailureKind::PreviousJobInDoubt)
    );
    assert_eq!(written(device), before);
    device.acknowledge_in_doubt();
    for _ in 0..20 {
        assert_eq!(device.step(&mut job(1), Wait::NoWait), Step::Idle);
    }
    assert_eq!(written(device), before, "acknowledging reprinted");
}

// ── The toy printer ────────────────────────────────────────────────────────

fn toy(clock: &SimClock, fault: impl FnOnce(&mut ToyPrinter)) -> toy_printer::Toy {
    let mut printer = ToyPrinter::new(clock, Direction::Bidirectional, Completion::Reported);
    fault(&mut printer);
    toy_printer::session(printer, clock)
}

fn toy_recovers(clock: &SimClock) {
    let mut s = toy(clock, |_| {});
    assert_eq!(
        toy_printer::run(&mut s, 2, 1),
        Ok(Some(JobOutcome::Printed))
    );
}

#[test]
fn cover_open_and_media_out_before_the_job() {
    for (bits, reason) in [
        (COVER_OPEN, ReasonKind::CoverOpen),
        (MEDIA_OUT, ReasonKind::MediaEmpty),
    ] {
        let clock = SimClock::new();
        // Open for the first query, closed by the second.
        let mut s = toy(&clock, |p| p.queries.push_back(Query::Errors(bits)));
        let e = toy_printer::run(&mut s, 2, 1).unwrap_err();
        assert_eq!(e.kind, FailureKind::NotReady);
        assert!(!e.effect_started && !s.link().job_started);
        let status = e.status.expect("the printer's own words");
        assert_eq!(status.reasons.severity(reason), Some(Severity::Error));
        assert!(!s.needs_acknowledgement());
        assert_eq!(
            toy_printer::run(&mut s, 2, 1),
            Ok(Some(JobOutcome::Printed))
        );
    }
    // The same on the Brother dialect.
    for bits in [common::COVER_OPEN, common::NO_MEDIA] {
        let clock = SimClock::new();
        let mut printer = ScriptedQl::new(&clock, common::Plan::new());
        printer
            .faults
            .queue(PrinterOp::Query, PrinterEffect::Error(bits));
        let mut s = session(printer, &clock);
        let e = run(&mut s, &mut job(2), &ticket(1)).unwrap_err();
        assert_eq!(e.kind, FailureKind::NotReady);
        assert!(!s.link().job_started);
        assert_eq!(
            run(&mut s, &mut job(2), &ticket(1)),
            Ok(Some(JobOutcome::Printed))
        );
    }
}

#[test]
fn cover_open_and_media_out_mid_job() {
    for bits in [COVER_OPEN, MEDIA_OUT] {
        let clock = SimClock::new();
        let mut s = toy(&clock, |p| p.pages.extend([Page::Ok, Page::Errors(bits)]));
        let got = toy_printer::run(&mut s, 3, 1);
        let Ok(Some(JobOutcome::Failed(f))) = got else {
            panic!("{got:?}")
        };
        assert_eq!(f.kind, FailureKind::ReportedByDevice);
        assert!(f.effect_started);
        assert_eq!((f.pages_completed, s.link().printed()), (1, 1));
        stays_silent(&mut s, &|_| 0);
        toy_recovers(&clock);
    }
    for bits in [common::COVER_OPEN, common::NO_MEDIA] {
        let clock = SimClock::new();
        let mut printer = ScriptedQl::new(&clock, common::Plan::new());
        printer
            .faults
            .queue_after(PrinterOp::Page, 1, PrinterEffect::Error(bits));
        let mut s = session(printer, &clock);
        let got = run(&mut s, &mut job(3), &ticket(1));
        assert!(
            matches!(&got, Ok(Some(JobOutcome::Failed(f))) if f.effect_started),
            "{got:?}"
        );
        assert_eq!(s.link().printed, 1);
        stays_silent(&mut s, &|_| 0);
    }
}

#[test]
fn the_cable_is_pulled_mid_job() {
    // Mid-page and between pages, on the toy printer.
    for rows in [1, toy_printer::HEIGHT / 2, toy_printer::HEIGHT + 3] {
        let clock = SimClock::new();
        let mut s = toy(&clock, |p| p.unplug_after_rows = Some(rows));
        let got = toy_printer::run(&mut s, 3, 1);
        assert!(
            matches!(
                got,
                Ok(Some(JobOutcome::InDoubt(
                    Doubt::Read(LinkError::Disconnected) | Doubt::Write { .. }
                )))
            ),
            "{rows}: {got:?}"
        );
        assert!(s.link().printed() <= 1);
        let wire = s.link().link.written().len();
        assert_eq!(
            toy_printer::run(&mut s, 3, 1).map_err(|e| e.kind),
            Err(FailureKind::PreviousJobInDoubt)
        );
        assert_eq!(s.link().link.written().len(), wire);
        toy_recovers(&clock);
    }
    // The Brother dialect, at a page.
    let clock = SimClock::new();
    let mut printer = ScriptedQl::new(&clock, common::Plan::new());
    printer
        .faults
        .queue_after(PrinterOp::Page, 1, PrinterEffect::PowerOff);
    let mut s = session(printer, &clock);
    let got = run(&mut s, &mut job(3), &ticket(1));
    assert!(matches!(got, Ok(Some(JobOutcome::InDoubt(_)))), "{got:?}");
    let wire = s.link().link.written().len();
    stays_silent(&mut s, &|_| 0);
    assert_eq!(s.link().link.written().len(), wire);
}

#[test]
fn no_reply_and_a_garbage_reply() {
    // Before the job: unreachable, nothing sent, and the next try works.
    for query in [Query::Silent, Query::Garbage] {
        let clock = SimClock::new();
        let mut s = toy(&clock, |p| p.queries.push_back(query));
        let e = toy_printer::run(&mut s, 2, 1).unwrap_err();
        assert_eq!(e.kind, FailureKind::Unreachable);
        assert!(!s.link().job_started);
        assert_eq!(
            toy_printer::run(&mut s, 2, 1),
            Ok(Some(JobOutcome::Printed))
        );
    }
    // After a page: in doubt, and never reprinted.
    for (page, doubt) in [
        (Page::Silent, Doubt::NoCompletion),
        (Page::Garbage, Doubt::BadStatus),
    ] {
        let clock = SimClock::new();
        let mut s = toy(&clock, |p| p.pages.push_back(page));
        assert_eq!(
            toy_printer::run(&mut s, 2, 1),
            Ok(Some(JobOutcome::InDoubt(doubt)))
        );
        assert_eq!(s.link().printed(), 1);
        let wire = s.link().link.written().len();
        stays_silent(&mut s, &|_| 0);
        assert_eq!(s.link().link.written().len(), wire);
        toy_recovers(&clock);
    }
    for effect in [PrinterEffect::Silent, PrinterEffect::Garbage] {
        let clock = SimClock::new();
        let mut printer = ScriptedQl::new(&clock, common::Plan::new());
        printer.faults.queue(PrinterOp::Page, effect);
        let mut s = session(printer, &clock);
        let got = run(&mut s, &mut job(2), &ticket(1));
        assert!(matches!(got, Ok(Some(JobOutcome::InDoubt(_)))), "{got:?}");
        assert_eq!(s.link().printed, 1);
        let wire = s.link().link.written().len();
        stays_silent(&mut s, &|_| 0);
        assert_eq!(s.link().link.written().len(), wire);
    }
}

/// PRN05 preflight step 4: the attached printer is the expected model.
#[test]
fn another_model_is_refused_before_a_byte() {
    let clock = SimClock::new();
    let mut s = toy(&clock, |p| p.queries.push_back(Query::OtherModel));
    let e = toy_printer::run(&mut s, 2, 1).unwrap_err();
    assert_eq!(e.kind, FailureKind::WrongModel);
    assert!(!e.effect_started && !s.link().job_started);
    // One link, one device: the session does not change its mind.
    assert_eq!(
        toy_printer::run(&mut s, 2, 1).map_err(|e| e.kind),
        Err(FailureKind::WrongModel)
    );
    toy_recovers(&clock);

    // A sibling Brother model (0x39) that speaks almost the same language.
    let clock = SimClock::new();
    let mut printer = ScriptedQl::new(&clock, common::Plan::new());
    printer.model_code = 0x39;
    let mut s = session(printer, &clock);
    let e = run(&mut s, &mut job(1), &ticket(1)).unwrap_err();
    assert_eq!(e.kind, FailureKind::WrongModel);
    assert!(!s.link().job_started);
    assert_eq!(s.link().printed, 0);
    let mut s = session(ScriptedQl::new(&clock, common::Plan::new()), &clock);
    assert_eq!(
        run(&mut s, &mut job(1), &ticket(1)),
        Ok(Some(JobOutcome::Printed))
    );
}

/// A write-only link cannot be asked who is there: at best `Sent`.
#[test]
fn a_write_only_link_is_never_claimed_printed() {
    let clock = SimClock::new();
    let printer = ToyPrinter::new(&clock, Direction::WriteOnly, Completion::Reported);
    let mut s = toy_printer::session(printer, &clock);
    // With nothing to ask, the ticket has to name the medium.
    let mut job = toy_printer::job(2);
    let ticket = JobTicket {
        media: print_media::MediaRequest::Size {
            width: print_media::Hmm(u32::from(TOY_WIDTH_MM) * 100),
            length: None,
        },
        ..JobTicket::default()
    };
    s.start(&mut job, &ticket, Wait::NoWait).unwrap();
    let outcome = (0..100).find_map(|_| match s.step(&mut job, Wait::NoWait) {
        Step::Finished(o) => Some(o),
        _ => None,
    });
    assert_eq!(outcome, Some(JobOutcome::Sent));
}
