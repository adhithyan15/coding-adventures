//! One test per row of the README's "Behaviour decisions" table that the
//! other test files do not already hold (spec PRN32 section 11.1).

mod common;

use std::time::Duration;

use common::*;
use device_link::fake::{LinkEffect, LinkOp};
use device_link::ByteLink;
use mono_clock::{MonoClock, SimClock, Wait};
use print_session::{Session, SessionConfig};
use printer_dialect::StreamDialect;
use printer_model::*;

fn with<L: ByteLink>(link: L, clock: &SimClock, config: SessionConfig) -> Ql<L> {
    Session::new(
        brother_ql_raster::Ql800::new(brother_ql_raster::ModelLimits::QL_800),
        link,
        identity(),
        clock.clone(),
        clock.clone(),
        brother_ql_raster::QlGate {
            model: brother_ql_raster::ModelLimits::QL_800,
        },
        config,
    )
    .unwrap()
}

/// A status as the printer would send it while printing.
fn printing_status() -> [u8; 32] {
    let mut s = brother_ql_raster::encode_status(&brother_ql_raster::idle_status(62));
    (s[18], s[19]) = (6, 1);
    s
}

#[test]
fn drain_hears_a_printing_printer_and_writes_nothing() {
    let clock = SimClock::new();
    let mut printer = ScriptedQl::new(&clock, Plan::new());
    printer.link.push_incoming(&printing_status());
    let mut s = with(printer, &clock, config());
    let e = s.start(&mut job(1), &ticket(1), Wait::NoWait).unwrap_err();
    assert_eq!(e.kind, FailureKind::NotReady);
    assert!(s.link().link.written().is_empty());
    assert!(s.may_be_printing());
    // It listened for the quiet time, and not past the longest drain.
    let took = clock.now().0;
    assert!((100_000..=1_000_000).contains(&took), "{took}");
}

/// A later session with the same printer only listens too.
#[test]
fn may_be_printing_carries_over() {
    let clock = SimClock::new();
    let mut s = with(ScriptedQl::new(&clock, Plan::new()), &clock, config());
    s.assume_printing();
    assert_eq!(s.status(Wait::NoWait), Err(DeviceError::Busy));
    assert!(s.link().link.written().is_empty());
}

#[test]
fn brother_ql_asks_three_times_and_the_default_once() {
    for (config, silences, want_queries) in [
        (config(), 1, None),
        (SessionConfig::brother_ql(), 2, Some(3)),
        (SessionConfig::brother_ql(), 3, None),
    ] {
        let clock = SimClock::new();
        let mut printer = ScriptedQl::new(&clock, Plan::new());
        for _ in 0..silences {
            printer
                .faults
                .queue(PrinterOp::Query, PrinterEffect::Silent);
        }
        let mut s = with(printer, &clock, config);
        let got = s.start(&mut job(1), &ticket(1), Wait::NoWait);
        match want_queries {
            Some(n) => assert_eq!((got.is_ok(), s.link().queries), (true, n)),
            None => assert_eq!(got.unwrap_err().kind, FailureKind::Unreachable),
        }
    }
}

#[test]
fn the_ql_dialect_wants_printing_before_completed() {
    assert!(
        brother_ql_raster::Ql800::new(brother_ql_raster::ModelLimits::QL_800)
            .completion_needs_busy()
    );
}

#[test]
fn the_whole_job_has_a_limit_and_an_earlier_one_of_the_callers_wins() {
    for (limit_s, job_s, ends_after) in [(None, 2, 2), (Some(1), 30, 1)] {
        let clock = SimClock::new();
        let mut printer = ScriptedQl::new(&clock, Plan::new());
        printer.faults.queue(PrinterOp::Page, PrinterEffect::Silent);
        let config = SessionConfig {
            job: Duration::from_secs(job_s),
            ..SessionConfig::default()
        };
        let mut s = with(printer, &clock, config);
        let mut j = job(1);
        let limit = limit_s.map_or(Wait::NoWait, |s| {
            Wait::after(&clock, Duration::from_secs(s))
        });
        let began = clock.now();
        s.start(&mut j, &ticket(1), limit).unwrap();
        let outcome = (0..10_000).find_map(|_| match s.step(&mut j, Wait::NoWait) {
            Step::Finished(o) => Some(o),
            _ => None,
        });
        assert_eq!(outcome, Some(JobOutcome::InDoubt(Doubt::Deadline)));
        let took = clock.now().saturating_since(began);
        assert!(took >= Duration::from_secs(ends_after), "{took:?}");
        assert!(took < Duration::from_secs(ends_after + 1), "{took:?}");
    }
}

#[test]
fn each_further_page_adds_to_the_job_limit() {
    // The second page is never reported; the job ends at 2 s + 3 s.
    let clock = SimClock::new();
    let mut printer = ScriptedQl::new(&clock, Plan::new());
    printer
        .faults
        .queue_after(PrinterOp::Page, 1, PrinterEffect::Silent);
    let config = SessionConfig {
        job: Duration::from_secs(2),
        job_per_page: Duration::from_secs(3),
        ..SessionConfig::default()
    };
    let mut s = with(printer, &clock, config);
    let began = clock.now();
    let outcome = run(&mut s, &mut job(2), &ticket(1));
    assert_eq!(outcome, Ok(Some(JobOutcome::InDoubt(Doubt::Deadline))));
    assert!(clock.now().saturating_since(began) >= Duration::from_secs(5));
}

#[test]
fn a_missing_ready_after_the_last_page_costs_only_the_tail() {
    let clock = SimClock::new();
    let mut printer = ScriptedQl::new(&clock, Plan::new());
    printer
        .faults
        .queue(PrinterOp::Page, PrinterEffect::DropReady);
    let mut s = with(printer, &clock, config());
    let began = clock.now();
    assert_eq!(
        run(&mut s, &mut job(1), &ticket(1)),
        Ok(Some(JobOutcome::Printed))
    );
    let took = clock.now().saturating_since(began);
    assert!(took >= Duration::from_millis(500), "{took:?}");
    assert!(took < Duration::from_secs(1), "{took:?}");
}

#[test]
fn four_failed_reads_in_a_row_are_tolerated_and_five_are_not() {
    for (failures, ok) in [(4, true), (5, false)] {
        let clock = SimClock::new();
        let mut plan = Plan::new();
        for _ in 0..failures {
            plan.queue(LinkOp::Read, LinkEffect::Os(5));
        }
        let mut s = with(ScriptedQl::new(&clock, plan), &clock, config());
        let got = s.start(&mut job(1), &ticket(1), Wait::NoWait);
        assert_eq!(got.is_ok(), ok, "{failures}: {got:?}");
    }
}

/// A failure the printer reported itself, after bytes had gone, still needs a
/// person.
#[test]
fn a_reported_error_mid_job_needs_a_person() {
    let clock = SimClock::new();
    let mut printer = ScriptedQl::new(&clock, Plan::new());
    printer
        .faults
        .queue(PrinterOp::Page, PrinterEffect::Error(COVER_OPEN));
    let mut s = with(printer, &clock, config());
    let got = run(&mut s, &mut job(1), &ticket(1));
    assert!(matches!(got, Ok(Some(JobOutcome::Failed(ref f))) if f.effect_started));
    assert!(s.needs_acknowledgement());
    let again = s.start(&mut job(1), &ticket(1), Wait::NoWait).unwrap_err();
    assert_eq!(again.kind, FailureKind::PreviousJobInDoubt);
}

#[test]
fn cooling_extensions_are_on_by_default_and_off_for_brother_ql() {
    assert_eq!(SessionConfig::default().max_extensions, 5);
    assert_eq!(SessionConfig::brother_ql().max_extensions, 0);
}
