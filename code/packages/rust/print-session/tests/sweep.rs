//! A seeded sweep over link faults, printer behaviour, stale replies before
//! and during a job, crashes, and a restart over saved state.
//!
//! One thing no session can see, and this sweep therefore does not inject: two
//! stale replies that together are exactly a page's own "printing" and "done".
//! A reply carries no job, so at most one stale reply is put in mid-job.

// A refused start carries the printer's status, as in the library.
#![allow(clippy::result_large_err)]

mod toy_printer;

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::time::Duration;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use device_link::*;
use mono_clock::{SimClock, Wait};
use print_session::{Session, SessionConfig};
use printer_dialect::testing::toy::*;
use printer_model::*;
use toy_printer::*;

const SEEDS: u64 = if cfg!(debug_assertions) {
    10_000
} else {
    100_000
};

/// The printer and everything wrong with the way to it. It outlives a session,
/// as a printer outlives the program talking to it.
struct Wire {
    printer: ToyPrinter,
    rng: SplitMix64,
    clock: SimClock,
    percent: u64,
    /// Replies held back or repeated.
    late: VecDeque<Vec<u8>>,
    crashes: bool,
    /// The one stale reply still to be slipped in mid-job.
    stale: Option<u8>,
}

#[derive(Clone)]
struct Chaos(Rc<RefCell<Wire>>);

impl ByteLink for Chaos {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        let w = &mut *self.0.borrow_mut();
        if w.rng.bounded(100) >= w.percent {
            return w.printer.write(data, wait);
        }
        let failed = |error, n| {
            Err(WriteError {
                error,
                progress: Progress::AtLeast(n),
            })
        };
        match w.rng.bounded(6) {
            0 => failed(LinkError::Timeout, 0),
            1 => {
                let n = w.rng.bounded(data.len() as u64 + 1) as usize;
                let _ = w.printer.write(&data[..n], wait);
                failed(LinkError::Timeout, n)
            }
            2 => {
                let _ = w.printer.write(data, wait);
                failed(LinkError::Protocol, 0)
            }
            3 => {
                w.printer.link.disconnect();
                w.printer.write(data, wait)
            }
            4 => {
                let result = w.printer.write(data, wait);
                w.clock.advance(Duration::from_secs(w.rng.bounded(120)));
                result
            }
            _ if w.crashes => {
                if w.rng.bounded(2) == 0 {
                    let _ = w.printer.write(data, wait);
                }
                panic!("crash")
            }
            _ => w.printer.write(data, wait),
        }
    }

    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        let w = &mut *self.0.borrow_mut();
        if w.printer.job_started && w.rng.bounded(20) == 0 {
            if let Some(event) = w.stale.take() {
                let reply = toy_reply(TOY_MODEL, event, 0, TOY_WIDTH_MM);
                buf[..reply.len()].copy_from_slice(&reply);
                return Ok(reply.len());
            }
        }
        if w.rng.bounded(100) >= w.percent {
            if let Some(held) = w.late.pop_front() {
                buf[..held.len()].copy_from_slice(&held);
                return Ok(held.len());
            }
            return w.printer.read(buf, wait);
        }
        match w.rng.bounded(7) {
            // Lost.
            0 => w.printer.read(buf, wait).map(|_| 0),
            // Held back.
            1 => {
                if let Ok(n @ 1..) = w.printer.read(buf, wait) {
                    w.late.push_back(buf[..n].to_vec());
                }
                Ok(0)
            }
            // Cut short.
            2 => match w.printer.read(buf, wait) {
                Ok(n @ 1..) => Ok(w.rng.bounded(n as u64) as usize),
                other => other,
            },
            3 => Err(LinkError::Timeout),
            4 => Err(LinkError::Protocol),
            5 => {
                w.printer.link.disconnect();
                w.printer.read(buf, wait)
            }
            _ => {
                let result = w.printer.read(buf, wait);
                w.clock.advance(Duration::from_secs(w.rng.bounded(120)));
                result
            }
        }
    }

    fn properties(&self) -> LinkProperties {
        self.0.borrow().printer.link.properties()
    }

    fn close(&mut self) -> Result<(), LinkError> {
        Ok(())
    }
}

type Swept = Session<ToyDialect, Chaos, SimClock, SimClock, ToyGate>;

fn config() -> SessionConfig {
    SessionConfig {
        chunk_bytes: 512,
        max_polls: 40,
        ..SessionConfig::default()
    }
}

/// The job bytes the printer was sent: everything but the queries.
fn job_bytes(written: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < written.len() {
        match toy_command(&written[at..]) {
            Ok(Some(command)) => {
                if command.op != b'Q' {
                    out.extend_from_slice(&written[at..at + command.len]);
                }
                at += command.len;
            }
            _ => {
                out.extend_from_slice(&written[at..]);
                break;
            }
        }
    }
    out
}

fn ticket(copies: u16) -> JobTicket {
    JobTicket {
        copies,
        ..JobTicket::default()
    }
}

/// What a clean print of this job sends.
fn canonical(pages: u32, copies: u16) -> Vec<u8> {
    let clock = SimClock::new();
    let printer = ToyPrinter::new(&clock, Direction::Bidirectional, Completion::Reported);
    let mut s = toy_printer::session(printer, &clock);
    let mut work = job(pages);
    s.start(&mut work, &ticket(copies), Wait::NoWait).unwrap();
    while !matches!(s.step(&mut work, Wait::NoWait), Step::Finished(_)) {}
    job_bytes(s.link().link.written())
}

#[test]
fn a_seeded_sweep_of_faults_stale_replies_and_restarts() {
    // The crashes here are meant; anything else still prints.
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !info.to_string().contains("crash") {
            default(info);
        }
    }));
    let mut clean = BTreeMap::new();
    for pages in 1..=3u32 {
        for copies in 1..=2u16 {
            clean.insert((pages, copies), canonical(pages, copies));
        }
    }
    let (mut printed_cases, mut doubts, mut restarts) = (0, 0, 0);
    for seed in 0..SEEDS {
        let mut rng = SplitMix64::new(0x0D10_0052 ^ seed);
        let pages = 1 + rng.bounded(3) as u32;
        let copies = 1 + rng.bounded(2) as u16;
        let completion = [
            Completion::Reported,
            Completion::Reported,
            Completion::Reported,
            Completion::InferredFromIdle,
            Completion::None,
        ][rng.bounded(5) as usize];
        let clock = SimClock::new();
        let mut printer = ToyPrinter::new(&clock, Direction::Bidirectional, completion);
        let odd = [
            Page::Silent,
            Page::Garbage,
            Page::Cooling,
            Page::DropReady,
            Page::Hold,
            Page::Lost,
            Page::Unplug,
            Page::Errors(1),
        ];
        for _ in 0..pages * u32::from(copies) {
            printer.pages.push_back(match rng.bounded(5) {
                0 => odd[rng.bounded(8) as usize],
                _ => Page::Ok,
            });
        }
        let events = [event::BUSY, event::PAGE_DONE, event::READY, event::CONTINUE];
        // Left over from an earlier job.
        if rng.bounded(4) == 0 {
            for _ in 0..rng.bounded(20) {
                let reply = toy_reply(TOY_MODEL, events[rng.bounded(4) as usize], 0, TOY_WIDTH_MM);
                printer.link.push_incoming(&reply);
            }
        }
        let stale = (rng.bounded(3) == 0).then(|| events[rng.bounded(4) as usize]);
        let percent = [2, 5, 15, 40][rng.bounded(4) as usize];
        let crashes = rng.bounded(3) == 0;
        let wire = Rc::new(RefCell::new(Wire {
            printer,
            rng: SplitMix64::new(seed ^ 0x55AA),
            clock: clock.clone(),
            percent,
            late: VecDeque::new(),
            crashes,
            stale,
        }));
        let open = |in_doubt: bool| -> Swept {
            let link = Chaos(wire.clone());
            let dialect = ToyDialect::new(status_model(completion));
            let (id, c, p) = (identity(), clock.clone(), clock.clone());
            match in_doubt {
                true => Session::new_in_doubt(dialect, link, id, c, p, ToyGate, config()),
                false => Session::new(dialect, link, id, c, p, ToyGate, config()).unwrap(),
            }
        };
        let written = || job_bytes(wire.borrow().printer.link.written());
        let sent = || wire.borrow().printer.link.written().len();
        let mut s = open(false);
        let mut work = job(pages);
        let t = ticket(copies);
        let start = catch_unwind(AssertUnwindSafe(|| s.start(&mut work, &t, Wait::NoWait)));
        if let Ok(Err(_)) = start {
            let started = wire.borrow().printer.job_started;
            assert!(!started, "a refused start wrote, seed {seed}");
            continue;
        }
        let mut outcome = None;
        for _ in 0..3_000 {
            if rng.bounded(200) == 0 {
                clock.advance(Duration::from_secs(rng.bounded(200)));
            }
            match catch_unwind(AssertUnwindSafe(|| s.step(&mut work, Wait::NoWait))) {
                Ok(Step::Finished(o)) => {
                    outcome = Some(o);
                    break;
                }
                Ok(Step::Idle) => break,
                _ => {}
            }
        }
        let total = pages * u32::from(copies);
        let printed = wire.borrow().printer.printed();
        let whole = &clean[&(pages, copies)];
        if wire.borrow().printer.job_started {
            assert!(whole.starts_with(&written()), "not a prefix, seed {seed}");
        }
        assert!(printed <= total, "printed twice, seed {seed}");
        let Some(outcome) = outcome else {
            assert!(written().len() <= 4, "no outcome, seed {seed}");
            continue;
        };
        match &outcome {
            JobOutcome::Printed => {
                printed_cases += 1;
                assert_eq!(completion, Completion::Reported, "seed {seed}");
                assert_eq!(printed, total, "seed {seed}");
            }
            JobOutcome::Sent => assert_ne!(completion, Completion::Reported, "seed {seed}"),
            JobOutcome::Failed(f) if !f.effect_started => {
                let started = wire.borrow().printer.job_started;
                assert!(!started, "clean after bytes, seed {seed}");
            }
            _ => {}
        }
        let needs = matches!(outcome, JobOutcome::InDoubt(_))
            || matches!(&outcome, JobOutcome::Failed(f) if f.effect_started);
        if !needs {
            continue;
        }
        doubts += 1;
        assert!(s.needs_acknowledgement(), "not latched, seed {seed}");
        // This session, and one restarted over the saved latch.
        for mut latched in [s, open(true)] {
            let before = sent();
            let mut again = job(pages);
            assert!(latched.start(&mut again, &t, Wait::NoWait).is_err());
            assert!(latched.status(Wait::NoWait).is_err());
            assert!(matches!(latched.step(&mut again, Wait::NoWait), Step::Idle));
            assert_eq!(sent(), before, "latched but wrote, seed {seed}");
        }
        restarts += 1;
    }
    assert!(
        printed_cases > SEEDS / 20 && doubts > SEEDS / 10 && restarts == doubts,
        "{printed_cases} {doubts} {restarts}"
    );
}
