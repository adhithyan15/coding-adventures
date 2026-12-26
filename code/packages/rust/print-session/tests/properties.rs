//! PS-P1 to PS-P8 (without P9, holds) with mutants. A mutant is the behaviour
//! a broken engine would show, produced by a wrapper around the real parts.

mod common;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use common::*;
use device_link::fake::{LinkEffect, LinkOp, MemoryLink};
use device_link::*;
use mono_clock::{SimClock, Wait};
use printer_model::*;

const SEED: u64 = 0x0D10_0050;

fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: 120,
        max_retries: 100,
        max_shrink_steps: 10,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

/// One fault somewhere in a one-page job.
fn fault(rng: &mut SplitMix64) -> (bool, u32, LinkEffect) {
    let effect = match rng.bounded(4) {
        0 => LinkEffect::Timeout,
        1 => LinkEffect::Partial {
            accept: rng.bounded(3000) as usize,
        },
        2 => LinkEffect::Disconnect {
            after: rng.bounded(3000) as usize,
        },
        _ => LinkEffect::Busy,
    };
    (rng.bounded(2) == 0, rng.bounded(9) as u32, effect)
}

fn plan(&(write, at, effect): &(bool, u32, LinkEffect)) -> Plan {
    let mut p = Plan::new();
    let op = if write { LinkOp::Write } else { LinkOp::Read };
    p.queue_after(op, at, effect);
    p
}

/// Mutant engine for PS-P1: writes a chunk again after a failure.
struct Retries(ScriptedQl);
impl ByteLink for Retries {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        // A retry with a fresh deadline.
        self.0
            .write(data, wait)
            .or_else(|_| self.0.write(data, Wait::NoWait))
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.0.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.0.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.0.close()
    }
}

fn job_part(wire: &[u8]) -> &[u8] {
    &wire[QUERY_BYTES.min(wire.len())..]
}

#[test]
fn ps_p1_each_job_byte_at_most_once() {
    let property = |retry: bool| {
        let job_bytes = canonical(1);
        check(fault, move |f| {
            let clock = SimClock::new();
            let printer = ScriptedQl::new(&clock, plan(f));
            let wire = if retry {
                let mut s = session(Retries(printer), &clock);
                let _ = run(&mut s, &mut job(1), &ticket(1));
                s.link().0.link.written().to_vec()
            } else {
                let mut s = session(printer, &clock);
                let _ = run(&mut s, &mut job(1), &ticket(1));
                s.link().link.written().to_vec()
            };
            // A fault on the query itself leaves at most a partial query.
            wire.len() <= QUERY_BYTES || job_bytes.starts_with(job_part(&wire))
        })
    };
    assert_eq!(property(false), Verdict::Pass);
    assert_ne!(property(true), Verdict::Pass);
}

#[test]
fn ps_p2_a_refused_start_sends_no_job_byte() {
    let property = |sends_first: bool| {
        check(
            |rng| (rng.bounded(3), fault(rng)),
            move |(condition, f)| {
                let clock = SimClock::new();
                let mut printer = ScriptedQl::new(&clock, plan(f));
                match condition {
                    0 => printer.errors = COVER_OPEN,
                    1 => printer.width_mm = 0,
                    _ => {}
                }
                let mut s = session(printer, &clock);
                if sends_first {
                    // Mutant: the job's preamble goes out before the checks.
                    let mut early = canonical(1);
                    early.truncate(430);
                    let mut printer = ScriptedQl::new(&clock, plan(f));
                    let _ = printer.write(&early, Wait::NoWait);
                    printer.errors = COVER_OPEN;
                    s = session(printer, &clock);
                }
                match s.start(&mut job(1), &ticket(1), Wait::NoWait) {
                    Err(e) => !e.effect_started && !s.link().job_started,
                    Ok(()) => !s.link().job_started,
                }
            },
        )
    };
    assert_eq!(property(false), Verdict::Pass);
    assert_ne!(property(true), Verdict::Pass);
}

/// How a test reads an outcome: honestly, or with a bug.
type Read = fn(JobOutcome) -> JobOutcome;
const HONEST: Read = |o| o;

fn ps_p3(read: Read) -> Verdict {
    check(
        |rng| (rng.bounded(4), 1 + rng.bounded(3) as u32),
        move |&(effect, pages)| {
            let clock = SimClock::new();
            let mut printer = ScriptedQl::new(&clock, Plan::new());
            let at = pages - 1;
            match effect {
                0 => printer
                    .faults
                    .queue_after(PrinterOp::Page, at, PrinterEffect::DropCompleted),
                1 => printer
                    .faults
                    .queue_after(PrinterOp::Page, at, PrinterEffect::Silent),
                _ => {}
            }
            let mut s = session(printer, &clock);
            let got = run(&mut s, &mut job(pages), &ticket(1));
            match got.ok().flatten().map(read) {
                Some(JobOutcome::Printed) => s.link().completions == pages,
                _ => true,
            }
        },
    )
}

#[test]
fn ps_p3_printed_needs_every_report() {
    assert_eq!(ps_p3(HONEST), Verdict::Pass);
    // Mutant: accepted bytes count as printed.
    assert_ne!(
        ps_p3(|o| match o {
            JobOutcome::InDoubt(_) => JobOutcome::Printed,
            other => other,
        }),
        Verdict::Pass
    );
}

fn ps_p4(read: Read) -> Verdict {
    check(fault, move |f| {
        let clock = SimClock::new();
        let mut s = session(ScriptedQl::new(&clock, plan(f)), &clock);
        let got = run(&mut s, &mut job(1), &ticket(1));
        match got {
            // No printer error was scripted, so after the first job write the
            // only honest answers are Printed and InDoubt.
            Ok(Some(o)) if s.link().link.written().len() > QUERY_BYTES => {
                matches!(read(o), JobOutcome::Printed | JobOutcome::InDoubt(_))
            }
            _ => true,
        }
    })
}

#[test]
fn ps_p4_link_failure_after_a_write_is_in_doubt() {
    assert_eq!(ps_p4(HONEST), Verdict::Pass);
    // Mutant: a write timeout is reported as a clean failure.
    assert_ne!(
        ps_p4(|o| match o {
            JobOutcome::InDoubt(Doubt::Write { .. }) => {
                JobOutcome::Failed(Failure::before_effect(FailureKind::Unreachable, None))
            }
            other => other,
        }),
        Verdict::Pass
    );
}

#[test]
fn ps_p5_no_io_while_in_doubt() {
    let property = |clears_itself: bool| {
        check(
            |rng| 1 + rng.bounded(3) as u32,
            move |&pages| {
                let clock = SimClock::new();
                let mut printer = ScriptedQl::new(&clock, Plan::new());
                printer
                    .faults
                    .queue(PrinterOp::Page, PrinterEffect::DropCompleted);
                let mut s = session(printer, &clock);
                let _ = run(&mut s, &mut job(pages), &ticket(1));
                if clears_itself {
                    s.acknowledge_in_doubt(); // mutant: the latch does not hold
                }
                let before = s.link().link.faults().calls();
                let again = s.start(&mut job(1), &ticket(1), Wait::NoWait);
                again.is_err_and(|e| e.kind == FailureKind::PreviousJobInDoubt)
                    && s.link().link.faults().calls() == before
            },
        )
    };
    assert_eq!(property(false), Verdict::Pass);
    assert_ne!(property(true), Verdict::Pass);
}

#[test]
fn ps_p6_a_frozen_clock_still_ends() {
    let property = |polls: u32| {
        check(
            |rng| rng.bounded(3),
            move |&n| {
                // The session's clock never moves: its pauses go to another.
                let frozen = SimClock::new();
                let mut printer = ScriptedQl::new(&SimClock::new(), Plan::new());
                printer.faults.queue(
                    PrinterOp::Page,
                    [
                        PrinterEffect::Silent,
                        PrinterEffect::DropCompleted,
                        PrinterEffect::DropReady,
                    ][n as usize],
                );
                let mut s = print_session::Session::new(
                    brother_ql_raster::Ql800::new(brother_ql_raster::ModelLimits::QL_800),
                    printer,
                    identity(),
                    frozen,
                    SimClock::new(),
                    brother_ql_raster::QlGate {
                        model: brother_ql_raster::ModelLimits::QL_800,
                    },
                    print_session::SessionConfig {
                        max_polls: polls,
                        ..config()
                    },
                )
                .unwrap();
                run(&mut s, &mut job(1), &ticket(1)).is_ok_and(|o| o.is_some())
            },
        )
    };
    assert_eq!(property(200), Verdict::Pass);
    // Mutant: a wait bounded by the deadline only.
    assert_ne!(property(u32::MAX), Verdict::Pass);
}

/// Mutant engine for PS-P7: asks for status while a page is going out.
struct PollsWhilePrinting(ScriptedQl);
impl ByteLink for PollsWhilePrinting {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        self.0.write(data, wait)?;
        if self.0.job_started {
            self.0.write(&[0x1B, 0x69, 0x53], wait)?;
        }
        Ok(())
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.0.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.0.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.0.close()
    }
}

#[test]
fn ps_p7_one_query_before_the_job_and_none_during_it() {
    let property = |polls: bool| {
        check(
            |rng| 1 + rng.bounded(3) as u32,
            move |&pages| {
                let clock = SimClock::new();
                let printer = ScriptedQl::new(&clock, Plan::new());
                if polls {
                    let mut s = session(PollsWhilePrinting(printer), &clock);
                    let _ = run(&mut s, &mut job(pages), &ticket(1));
                    s.link().0.queries == 1
                } else {
                    let mut s = session(printer, &clock);
                    let _ = run(&mut s, &mut job(pages), &ticket(1));
                    s.link().queries == 1 && !s.link().queried_while_printing
                }
            },
        )
    };
    assert_eq!(property(false), Verdict::Pass);
    assert_ne!(property(true), Verdict::Pass);
}

fn ps_p8(read: Read) -> Verdict {
    check(
        |rng| 1 + rng.bounded(3) as u32,
        move |&pages| {
            let clock = SimClock::new();
            let link =
                MemoryLink::new(clock.clone(), properties(Direction::WriteOnly), Plan::new());
            let mut s = session(ScriptedQl::over(link), &clock);
            let mut t = ticket(1);
            t.media = print_media::MediaRequest::Size {
                width: print_media::Hmm(6200),
                length: None,
            };
            let got = run(&mut s, &mut job(pages), &t);
            got.ok().flatten().map(read) == Some(JobOutcome::Sent)
        },
    )
}

#[test]
fn ps_p8_write_only_is_never_printed() {
    assert_eq!(ps_p8(HONEST), Verdict::Pass);
    assert_ne!(ps_p8(|_| JobOutcome::Printed), Verdict::Pass);
}
