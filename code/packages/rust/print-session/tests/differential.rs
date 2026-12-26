//! The session beside a second implementation of the same protocol, on the
//! same pretend QL and the same faults.
//!
//! The reference is a straight blocking loop: ask, check, write each page,
//! wait for its two reports. It shares the encoder and the reply parser with
//! the session, and none of its control. Outcomes are compared as what they
//! mean for the person:
//!
//! | class   | reference                          | session                       |
//! |---------|------------------------------------|-------------------------------|
//! | Printed | every page reported                | `Printed`                     |
//! | Refused | stopped before the first job byte  | refused start, clean `Failed` |
//! | Doubt   | stopped after it                   | `InDoubt`, `Failed` after it  |
//!
//! Where the two differ, the session must be the more careful one, and the
//! difference is named in [`NAMED`].

mod common;

use brother_ql_raster::{parse_status, ModelLimits, Phase, Ql800, QlStatus, StatusKind};
use common::*;
use device_link::fake::{LinkEffect, LinkOp};
use device_link::{ByteLink, LinkError};
use mono_clock::{SimClock, Wait};
use print_raster::RasterSpec;
use printer_dialect::{Boundary, Emit, JobEncoder, JobHeader, JobPhase, StreamDialect};
use printer_model::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Printed,
    Refused,
    Doubt,
}

/// The job as chunks, each marked if it ends a page.
fn chunks(pages: u32) -> Vec<(Vec<u8>, bool)> {
    let mut j = job(pages);
    let specs = vec![RasterSpec::mono(696, 200, 300); pages as usize];
    let tag = *j.tag();
    let header = JobHeader {
        tag: &tag,
        page_count: pages,
        page_specs: &specs,
    };
    let mut dialect = Ql800::new(ModelLimits::QL_800);
    let media = dialect
        .capabilities(&identity())
        .media
        .resolved
        .into_iter()
        .find(|r| {
            Some(&r.media) == brother_ql_raster::media_continuous(62, &ModelLimits::QL_800).as_ref()
        })
        .unwrap();
    let mut encoder = dialect.begin_job(&header, &media, &ticket(1)).unwrap();
    let mut out = vec![0; config().chunk_bytes];
    let mut all = Vec::new();
    while let Emit::Bytes { len, boundary } = encoder.next(&mut j, &mut out).unwrap() {
        all.push((
            out[..len].to_vec(),
            matches!(boundary, Boundary::PageEnd { .. }),
        ));
    }
    all
}

/// The reference's replies, and whether the link is gone.
#[derive(Default)]
struct Replies {
    held: Vec<u8>,
    failed_reads: u32,
}

impl Replies {
    /// The next whole status, if one can be had without waiting longer than
    /// `polls` reads. `Err` ends the attempt.
    fn next(&mut self, link: &mut ScriptedQl, polls: u32) -> Result<Option<QlStatus>, ()> {
        for _ in 0..polls {
            while self.held.len() >= 32 {
                match parse_status(&self.held[..32]) {
                    Ok(status) => {
                        self.held.drain(..32);
                        return Ok(Some(status));
                    }
                    Err(_) => {
                        self.held.remove(0);
                    }
                }
            }
            let mut buf = [0; 512];
            match link.read(&mut buf, Wait::NoWait) {
                Ok(n) => {
                    self.held.extend_from_slice(&buf[..n]);
                    self.failed_reads = 0;
                }
                Err(LinkError::Timeout) => {}
                Err(LinkError::Disconnected | LinkError::Closed) => return Err(()),
                Err(_) => {
                    self.failed_reads += 1;
                    if self.failed_reads >= 5 {
                        return Err(());
                    }
                }
            }
        }
        Ok(None)
    }
}

fn bad(s: &QlStatus) -> bool {
    s.errors.0 != 0 || matches!(s.kind, StatusKind::Error | StatusKind::TurnedOff)
}

fn reference(link: &mut ScriptedQl, pages: u32) -> Class {
    let mut dialect = Ql800::new(ModelLimits::QL_800);
    let mut query = [0; 512];
    let n = dialect
        .status_request(&identity(), JobPhase::Preflight, &mut query)
        .unwrap();
    let mut replies = Replies::default();
    let asked = link.write(&query[..n], Wait::NoWait).is_ok();
    let ready =
        asked && matches!(replies.next(link, 200), Ok(Some(s)) if !bad(&s) && s.media.is_some());
    if !ready {
        return Class::Refused;
    }
    let mut left = pages;
    for (chunk, ends_page) in chunks(pages) {
        if link.write(&chunk, Wait::NoWait).is_err() {
            return Class::Doubt;
        }
        if !ends_page {
            match replies.next(link, 1) {
                Ok(Some(s)) if bad(&s) => return Class::Doubt,
                Ok(_) => continue,
                Err(()) => return Class::Doubt,
            }
        }
        left -= 1;
        // "Printing", "completed", then "receiving" again, which only a
        // further page needs.
        let (mut printing, mut completed) = (false, false);
        loop {
            let Ok(Some(s)) = replies.next(link, 200) else {
                return Class::Doubt;
            };
            if bad(&s) {
                return Class::Doubt;
            }
            printing |= s.phase == Phase::Printing;
            completed |= printing && s.kind == StatusKind::Completed;
            let ready = s.kind == StatusKind::PhaseChange && s.phase == Phase::Receiving;
            if completed && (left == 0 || ready) {
                break;
            }
        }
    }
    Class::Printed
}

fn session_class(link: ScriptedQl, clock: &SimClock, pages: u32) -> Class {
    let mut s = session(link, clock);
    match run(&mut s, &mut job(pages), &ticket(1)) {
        Err(_) => Class::Refused,
        Ok(Some(JobOutcome::Printed)) => Class::Printed,
        Ok(Some(JobOutcome::Failed(f))) if !f.effect_started => Class::Refused,
        Ok(Some(JobOutcome::Failed(_) | JobOutcome::InDoubt(_))) => Class::Doubt,
        other => panic!("{other:?}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    Printer(PrinterOp, PrinterEffect),
    Link(LinkOp, LinkEffect),
}

/// Where the session is more careful than the reference, and why.
#[allow(clippy::type_complexity)]
const NAMED: [(&str, fn(Fault, u32) -> bool); 1] =
    [("a second 'completed' may be a second print", |fault, _| {
        fault == Fault::Printer(PrinterOp::Page, PrinterEffect::DuplicateCompleted)
    })];

fn scenarios() -> Vec<(Fault, u32)> {
    use PrinterEffect as E;
    let mut faults = vec![(Fault::None, 0)];
    for effect in [
        E::Silent,
        E::Garbage,
        E::Error(COVER_OPEN),
        E::Error(NO_MEDIA),
        E::Cooling,
        E::DropCompleted,
        E::DuplicateCompleted,
        E::DropReady,
        E::TurnedOff,
        E::PowerOff,
    ] {
        faults.extend((0..3).map(|at| (Fault::Printer(PrinterOp::Page, effect), at)));
    }
    for effect in [E::Silent, E::Garbage, E::Error(COVER_OPEN), E::PowerOff] {
        faults.push((Fault::Printer(PrinterOp::Query, effect), 0));
    }
    for at in 0..8 {
        for effect in [
            LinkEffect::Timeout,
            LinkEffect::Partial { accept: 100 },
            LinkEffect::Disconnect { after: 0 },
        ] {
            faults.push((Fault::Link(LinkOp::Write, effect), at));
        }
        for effect in [
            LinkEffect::ZeroLength,
            LinkEffect::Short { max: 3 },
            LinkEffect::Busy,
        ] {
            faults.push((Fault::Link(LinkOp::Read, effect), at));
        }
    }
    faults
}

fn printer(clock: &SimClock, fault: Fault, at: u32) -> ScriptedQl {
    let mut link = Plan::new();
    let mut device = PrinterPlan::new();
    match fault {
        Fault::None => {}
        Fault::Printer(op, effect) => device.queue_after(op, at, effect),
        Fault::Link(op, effect) => link.queue_after(op, at, effect),
    }
    let mut p = ScriptedQl::new(clock, link);
    p.faults = device;
    p
}

/// `twist` is the negative control's lie about the reference.
fn differences(twist: fn(Class) -> Class) -> (Vec<String>, [u32; 3]) {
    let mut found = Vec::new();
    let mut seen = [0; 3];
    for (fault, at) in scenarios() {
        let clock = SimClock::new();
        let want = twist(reference(&mut printer(&clock, fault, at), 3));
        let clock = SimClock::new();
        let got = session_class(printer(&clock, fault, at), &clock, 3);
        seen[got as usize] += 1;
        if want == got {
            continue;
        }
        let careful = got == Class::Doubt && want == Class::Printed;
        let named = NAMED.iter().any(|(_, is)| is(fault, at));
        if !(careful && named) {
            found.push(format!(
                "{fault:?} at {at}: reference {want:?}, session {got:?}"
            ));
        }
    }
    (found, seen)
}

#[test]
fn the_session_and_the_reference_agree() {
    let (found, seen) = differences(|class| class);
    assert!(found.is_empty(), "{found:#?}");
    assert!(seen.iter().all(|&n| n > 3), "{seen:?}");
}

/// Negative control: a reference that believed something else is noticed.
#[test]
fn a_wrong_reference_is_noticed() {
    let (found, _) = differences(|class| match class {
        Class::Doubt => Class::Printed,
        class => class,
    });
    assert!(!found.is_empty());
}
