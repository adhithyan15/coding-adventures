//! PRN26's validator fault rows, at the size this crate can show them: inject,
//! check the handling, then reset and pass a clean job on the same instance.
//!
//! The consumer here is a small model of a driver's validate-before-send: a
//! dry run over the whole job, then a gate that pushes each chunk before it is
//! "written" to a link (a byte vector).

mod common;

use command_stream::order::Machine;
use command_stream::stream::{Event, Mode, StreamParser};
use command_stream::testing::{FaultingValidator, ValidatorEffect, ValidatorOp, FAULT};
use command_stream::validate::{JobSummary, JobValidator, RuleId, ValidationError};
use command_stream::{Error, ErrorKind};
use common::*;
use ValidatorEffect::{AcceptEverything, Reject, RejectAfter};
use ValidatorOp::{Finish, ForJob, Push};

/// Header, two lines, end.
const JOB: &[u8] = b"H\x00\x02L\x02abL\x01cE";
/// The header promises two lines and one follows.
const BAD_JOB: &[u8] = b"H\x00\x02L\x02abE";
const INJECTED: RuleId = RuleId("T-INJ");

/// A real validator over the toy language: strict parser plus order rules.
struct Toy {
    parser: StreamParser,
    order: Machine,
    bytes: u64,
    failed: Option<ValidationError>,
}

fn order_error(kind: ErrorKind) -> Error {
    Error::new(0, kind)
}

impl Toy {
    fn new() -> Self {
        Toy {
            parser: StreamParser::new(&TOY, Mode::Strict, LIMITS),
            order: Machine::new(&TOY_ORDER),
            bytes: 0,
            failed: None,
        }
    }

    fn step(order: &mut Machine, event: Event<'_>) -> Result<(), Error> {
        match event {
            Event::Command(n) => order.step(n.id, &n.values).map_err(order_error),
            Event::Opaque { .. } => Err(order_error(ErrorKind::UnknownCommand)),
        }
    }
}

impl JobValidator for Toy {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        let Toy { parser, order, .. } = self;
        let result = parser.push(bytes, &mut |e| Toy::step(order, e));
        self.bytes += bytes.len() as u64;
        result.map_err(|e: Error| *self.failed.insert(e.into()))
    }

    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        let Toy { parser, order, .. } = self;
        let mut result = parser.finish(&mut |e| Toy::step(order, e));
        if result.is_ok() && !order.is_complete() {
            result = Err(order_error(ErrorKind::Truncated));
        }
        result.map_err(|e: Error| *self.failed.insert(e.into()))?;
        Ok(JobSummary {
            pages: 1,
            bytes: self.bytes,
            ..JobSummary::default()
        })
    }

    fn reset(&mut self) {
        *self = Toy::new();
    }
}

/// Each listed fault fires once, on the first call of its kind after `skip`.
fn script(
    mut faults: Vec<(ValidatorOp, u32, ValidatorEffect)>,
) -> impl FnMut(ValidatorOp) -> Option<ValidatorEffect> {
    move |op| {
        let at = faults.iter().position(|f| f.0 == op)?;
        if faults[at].1 > 0 {
            faults[at].1 -= 1;
            return None;
        }
        Some(faults.remove(at).2)
    }
}

#[derive(Debug, PartialEq)]
enum Outcome {
    /// Refused by the dry run: nothing was written.
    Rejected(RuleId),
    /// Refused while sending: earlier bytes are already out.
    InDoubt(RuleId),
    Sent(JobSummary),
}

fn send(validator: &mut dyn JobValidator, job: &[u8], link: &mut Vec<u8>) -> Outcome {
    let dry = job
        .chunks(3)
        .try_for_each(|c| validator.push(c))
        .and_then(|()| validator.finish());
    if let Err(e) = dry {
        validator.reset();
        return Outcome::Rejected(e.rule);
    }
    validator.reset();
    for chunk in job.chunks(3) {
        if let Err(e) = validator.push(chunk) {
            return Outcome::InDoubt(e.rule);
        }
        link.extend_from_slice(chunk);
    }
    match validator.finish() {
        Ok(summary) => Outcome::Sent(summary),
        Err(e) => Outcome::InDoubt(e.rule),
    }
}

fn clean_job_succeeds<V: JobValidator>(validator: &mut V) {
    validator.reset();
    let mut link = Vec::new();
    let summary = JobSummary {
        pages: 1,
        bytes: JOB.len() as u64,
        ..JobSummary::default()
    };
    assert_eq!(send(validator, JOB, &mut link), Outcome::Sent(summary));
    assert_eq!(link, JOB);
}

/// With no fault the wrapper is transparent, for good and bad jobs.
#[test]
fn without_faults_the_inner_validator_decides() {
    let mut v = FaultingValidator::for_job(Toy::new(), script(vec![])).unwrap();
    clean_job_succeeds(&mut v);
    v.reset();
    let mut link = Vec::new();
    assert_eq!(
        send(&mut v, BAD_JOB, &mut link),
        Outcome::Rejected(RuleId::PARSE)
    );
    assert!(link.is_empty());
    clean_job_succeeds(&mut v);
}

#[test]
fn a_rejection_when_the_validator_is_made() {
    let mut faults = script(vec![(ForJob, 0, Reject(INJECTED))]);
    let e = FaultingValidator::for_job(Toy::new(), &mut faults)
        .err()
        .expect("injected");
    assert_eq!((e.rule, e.at, e.cause), (INJECTED, 0, None));
    // The one-shot fault is spent: the next job gets its validator.
    let mut v = FaultingValidator::for_job(Toy::new(), &mut faults).unwrap();
    clean_job_succeeds(&mut v);
}

#[test]
fn a_rejection_in_the_dry_run_writes_nothing() {
    for fault in [(Push, 0), (Push, 2), (Finish, 0)] {
        let faults = script(vec![(fault.0, fault.1, Reject(INJECTED))]);
        let mut v = FaultingValidator::new(Toy::new(), faults);
        let mut link = Vec::new();
        assert_eq!(
            send(&mut v, JOB, &mut link),
            Outcome::Rejected(INJECTED),
            "{fault:?}"
        );
        assert!(link.is_empty(), "{fault:?}");
        clean_job_succeeds(&mut v);
    }
}

#[test]
fn a_failure_while_sending_holds_back_the_failing_chunk() {
    // The dry run makes 4 pushes and 1 finish; arm the gate's first push.
    let faults = script(vec![(Push, 4, RejectAfter { bytes: 7 })]);
    let mut v = FaultingValidator::new(Toy::new(), faults);
    let mut link = Vec::new();
    assert_eq!(send(&mut v, JOB, &mut link), Outcome::InDoubt(FAULT));
    // Chunks of 3: two fit in 7 bytes, the third is never written.
    assert_eq!(link, JOB[..6]);
    // It stays failed, with the same error, until reset.
    let first = v.push(b"E").unwrap_err();
    assert_eq!((first.rule, first.at), (FAULT, 7));
    assert_eq!(v.finish().unwrap_err(), first);
    clean_job_succeeds(&mut v);
}

#[test]
fn a_failure_at_the_end_of_sending() {
    let faults = script(vec![(Finish, 1, Reject(INJECTED))]);
    let mut v = FaultingValidator::new(Toy::new(), faults);
    let mut link = Vec::new();
    assert_eq!(send(&mut v, JOB, &mut link), Outcome::InDoubt(INJECTED));
    assert_eq!(link, JOB);
    clean_job_succeeds(&mut v);
}

#[test]
fn reject_after_is_exact_at_its_boundary() {
    let n = JOB.len() as u64;
    for (bytes, passes) in [(n, true), (n - 1, false), (0, false)] {
        for op in [ForJob, Push] {
            let faults = script(vec![(op, 0, RejectAfter { bytes })]);
            let mut v = FaultingValidator::for_job(Toy::new(), faults).unwrap();
            assert_eq!(v.push(JOB).is_ok(), passes, "{op:?} {bytes}");
            assert_eq!(v.finish().is_ok(), passes, "{op:?} {bytes}");
            clean_job_succeeds(&mut v);
        }
    }
    // Armed only at the end, after the bytes have gone past.
    let faults = script(vec![(Finish, 0, RejectAfter { bytes: 3 })]);
    let mut v = FaultingValidator::new(Toy::new(), faults);
    v.push(JOB).unwrap();
    assert_eq!(v.finish().unwrap_err().rule, FAULT);
    clean_job_succeeds(&mut v);
}

/// A validator that wrongly accepts: the bad job gets through, and an
/// independent strict reading at the far end of the link still refuses it.
#[test]
fn accept_everything_is_caught_by_the_receiver() {
    // Skipping only the final verdict matters for a job whose fault shows only
    // at the end: this one never says "end".
    let unfinished = &JOB[..JOB.len() - 1];
    for (op, bad) in [(ForJob, BAD_JOB), (Push, BAD_JOB), (Finish, unfinished)] {
        let faults = script(vec![(op, 0, AcceptEverything)]);
        let mut v = FaultingValidator::for_job(Toy::new(), faults).unwrap();
        v.push(bad).unwrap();
        assert_eq!(v.finish().map(|s| s.bytes), Ok(bad.len() as u64), "{op:?}");
        let mut receiver = Toy::new();
        let refused = receiver.push(bad).and_then(|()| receiver.finish());
        assert!(refused.is_err(), "{op:?}");
        // After reset the same instance judges honestly again.
        v.reset();
        assert!(v.push(bad).and_then(|()| v.finish()).is_err(), "{op:?}");
        clean_job_succeeds(&mut v);
    }
}

/// An inner failure latches too: a later fault cannot turn it into a yes.
#[test]
fn an_inner_failure_stays_failed() {
    let faults = script(vec![(Finish, 0, AcceptEverything)]);
    let mut v = FaultingValidator::new(Toy::new(), faults);
    let first = v.push(b"z").unwrap_err();
    assert_eq!(first.cause, Some(ErrorKind::UnknownCommand));
    assert_eq!(v.push(JOB).unwrap_err(), first);
    assert_eq!(v.finish().unwrap_err(), first);
    v.reset();
    // The fault was never consumed, so it now applies.
    assert!(v.finish().is_ok());
    clean_job_succeeds(&mut v);
}
