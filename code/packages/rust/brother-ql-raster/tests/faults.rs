//! A printer that goes wrong, and a job source that does. Every fault is
//! injected, shown to be handled (the job is never counted as printed, and
//! nothing is sent again), and recovered from (the next job prints).
//!
//! `FakePrinter` is `brother-ql-lang`'s decoder for the bytes and
//! `encode_status` for the replies: the printer half of PRN04's fake.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use brother_ql_lang::{DecodedEvent, DecodedPage, QlDecoder};
use brother_ql_raster::*;
use common::*;
use print_raster::{Raster, RasterError, RasterSpec, RowSource};
use printer_dialect::{Emit, EncodeError, JobEncoder, JobHeader, JobPhase, StreamDialect, Verdict};
use printer_model::{DeviceJob, JobSourceError, JobTag, JobTicket, PageData, ReasonKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PrinterFault {
    None,
    CoverOpen,
    NoMedia,
    CutterJam,
    PowerOff,
    /// Cooling is announced, then over, and the page prints.
    Cooling,
    /// The "completed" reply never arrives.
    LostCompletion,
    /// It arrives twice.
    DoubledCompletion,
    /// Junk and a cut-off reply before the good ones.
    Garbage,
}

struct FakePrinter {
    decoder: QlDecoder,
    fault: PrinterFault,
    pages: Vec<DecodedPage>,
}

fn reply(kind: StatusKind, phase: Phase, errors: u16, note: Notification) -> Vec<u8> {
    let mut s = idle_status(62);
    s.kind = kind;
    s.phase = phase;
    s.errors = ErrorSet(errors);
    s.notification = note;
    encode_status(&s).to_vec()
}

impl FakePrinter {
    fn new(fault: PrinterFault) -> Self {
        FakePrinter {
            decoder: QlDecoder::new(ModelLimits::QL_800),
            fault,
            pages: Vec::new(),
        }
    }

    /// Takes bytes and returns what the printer says about them.
    fn take(&mut self, bytes: &[u8]) -> Vec<u8> {
        use Notification::{CoolingFinished, CoolingStarted, None as Quiet};
        use PrinterFault as F;
        use StatusKind as K;
        let events = self.decoder.push(bytes).expect("a printable stream");
        let mut out = Vec::new();
        for event in events {
            let DecodedEvent::Page(page) = event else {
                continue;
            };
            let error = match self.fault {
                F::CoverOpen => Some(1 << 12),
                F::NoMedia => Some(1),
                F::CutterJam => Some(1 << 2),
                _ => None,
            };
            if let Some(bit) = error {
                out.extend(reply(K::Error, Phase::Receiving, bit, Quiet));
                continue;
            }
            if self.fault == F::PowerOff {
                out.extend(reply(K::TurnedOff, Phase::Receiving, 0, Quiet));
                continue;
            }
            if self.fault == F::Garbage {
                out.extend([0x55, 0x80, 0x00]);
                out.extend(&reply(K::Completed, Phase::Printing, 0, Quiet)[..7]);
            }
            out.extend(reply(K::PhaseChange, Phase::Printing, 0, Quiet));
            if self.fault == F::Cooling {
                for note in [CoolingStarted, CoolingFinished] {
                    out.extend(reply(K::Notification, Phase::Printing, 0, note));
                }
            }
            self.pages.push(page);
            let done = match self.fault {
                F::LostCompletion => 0,
                F::DoubledCompletion => 2,
                _ => 1,
            };
            for _ in 0..done {
                out.extend(reply(K::Completed, Phase::Printing, 0, Quiet));
            }
            out.extend(reply(K::PhaseChange, Phase::Receiving, 0, Quiet));
        }
        out
    }
}

#[derive(Debug, PartialEq)]
struct Outcome {
    /// Pages confirmed: a "completed" after this page's "printing".
    confirmed: u32,
    error: Option<ReasonKind>,
    lost: bool,
    extended: bool,
}

/// Sends one job of `pages` pages, stopping for good at the first error.
fn print(dialect: &mut Ql800, printer: &mut FakePrinter, pages: u32) -> Outcome {
    let rasters: Vec<Raster> = (0..pages).map(|_| page(696, 160)).collect();
    let specs: Vec<RasterSpec> = rasters.iter().map(Raster::spec).collect();
    let mut source = job(rasters);
    let tag = *source.tag();
    let header = JobHeader {
        tag: &tag,
        page_count: pages,
        page_specs: &specs,
    };
    let mut encoder = dialect
        .begin_job(&header, &media(62), &JobTicket::default())
        .unwrap();
    let mut outcome = Outcome {
        confirmed: 0,
        error: None,
        lost: false,
        extended: false,
    };
    let (mut out, mut held) = (vec![0; 700], Vec::new());
    let mut busy = false;
    while let Emit::Bytes { len, .. } = encoder.next(&mut source, &mut out).unwrap() {
        held.extend(printer.take(&out[..len]));
        loop {
            let framed = dialect.frame_status(&held);
            if let Some(Ok(frame)) = framed.frame {
                let report = dialect.interpret(&frame, JobPhase::Sending { page: 0 });
                match report.verdict {
                    Verdict::Busy => busy = true,
                    Verdict::PageDone if busy => {
                        busy = false;
                        outcome.confirmed += 1;
                    }
                    Verdict::Extend => outcome.extended = true,
                    Verdict::Lost => outcome.lost = true,
                    Verdict::Error => {
                        outcome.error = report.status.reasons.as_slice().first().map(|r| r.kind);
                    }
                    _ => {}
                }
            }
            if framed.consumed == 0 {
                break;
            }
            held.drain(..framed.consumed);
        }
        if outcome.error.is_some() || outcome.lost {
            break;
        }
    }
    outcome
}

#[test]
fn every_printer_fault_is_handled_and_recovered_from() {
    use PrinterFault as F;
    let sound = |confirmed| Outcome {
        confirmed,
        error: None,
        lost: false,
        extended: false,
    };
    let stopped = |kind| Outcome {
        error: Some(kind),
        ..sound(0)
    };
    for (fault, want) in [
        (F::None, sound(3)),
        (F::CoverOpen, stopped(ReasonKind::CoverOpen)),
        (F::NoMedia, stopped(ReasonKind::MediaEmpty)),
        (F::CutterJam, stopped(ReasonKind::CutterFault)),
        (
            F::PowerOff,
            Outcome {
                lost: true,
                ..sound(0)
            },
        ),
        (
            F::Cooling,
            Outcome {
                extended: true,
                ..sound(3)
            },
        ),
        // In doubt: never counted, never sent again.
        (F::LostCompletion, sound(0)),
        (F::DoubledCompletion, sound(3)),
        (F::Garbage, sound(3)),
    ] {
        let mut dialect = Ql800::new(ModelLimits::QL_800);
        let mut printer = FakePrinter::new(fault);
        assert_eq!(print(&mut dialect, &mut printer, 3), want, "{fault:?}");
        let stopped_early = want.error.is_some() || want.lost;
        assert_eq!(
            printer.pages.len(),
            if stopped_early { 0 } else { 3 },
            "{fault:?}: a page went twice, or went on after an error"
        );
        // Recovered: the operator clears it and the next job prints.
        let mut printer = FakePrinter::new(F::None);
        dialect.reset_framing();
        assert_eq!(print(&mut dialect, &mut printer, 1), sound(1), "{fault:?}");
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum SourceFault {
    None,
    Open,
    Row,
    Short,
    Panic,
    /// The job has another page count than the one accepted.
    Grown,
}

struct Source {
    inner: printer_model::testing::ScriptedJob,
    fault: SourceFault,
}

struct Rows {
    spec: RasterSpec,
    at: u32,
    fault: SourceFault,
}

impl RowSource for Rows {
    fn spec(&self) -> RasterSpec {
        self.spec
    }
    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError> {
        if self.at == 100 {
            match self.fault {
                SourceFault::Row => return Err(RasterError::AllocationFailed),
                SourceFault::Short => return Ok(false),
                SourceFault::Panic => panic!("an injected panic"),
                _ => {}
            }
        }
        out.fill(0);
        self.at += 1;
        Ok(self.at <= self.spec.height)
    }
}

impl DeviceJob for Source {
    fn tag(&self) -> &JobTag {
        self.inner.tag()
    }
    fn page_count(&self) -> u32 {
        self.inner.page_count() + u32::from(self.fault == SourceFault::Grown)
    }
    fn open_page(&mut self, index: u32) -> Result<PageData, JobSourceError> {
        if self.fault == SourceFault::Open {
            return Err(JobSourceError::Unavailable);
        }
        let spec = page(696, 160).spec();
        let _ = index;
        Ok(PageData::Rows(Box::new(Rows {
            spec,
            at: 0,
            fault: self.fault,
        })))
    }
}

fn encoder() -> QlEncoder {
    let specs = [page(696, 160).spec()];
    let tag = JobTag::new("t").unwrap();
    let header = JobHeader {
        tag: &tag,
        page_count: 1,
        page_specs: &specs,
    };
    Ql800::new(ModelLimits::QL_800)
        .begin_job(&header, &media(62), &JobTicket::default())
        .unwrap()
}

/// Runs to the end or the first error; the bytes written before it.
fn drive(encoder: &mut QlEncoder, source: &mut Source) -> (Vec<u8>, Option<EncodeError>) {
    let (mut all, mut out) = (Vec::new(), [0; 512]);
    loop {
        match encoder.next(source, &mut out) {
            Ok(Emit::Bytes { len, .. }) => all.extend_from_slice(&out[..len]),
            Ok(Emit::Done) => return (all, None),
            Err(e) => return (all, Some(e)),
        }
    }
}

#[test]
fn every_source_fault_stops_the_job_for_good() {
    use SourceFault as F;
    let sound = || Source {
        inner: job(vec![page(696, 160)]),
        fault: F::None,
    };
    let unavailable = EncodeError::Source(JobSourceError::Unavailable);
    for (fault, want) in [
        (F::Open, unavailable),
        (F::Row, unavailable),
        (F::Short, unavailable),
        (F::Panic, unavailable),
        (F::Grown, EncodeError::SpecChanged),
    ] {
        let mut e = encoder();
        let mut bad = sound();
        bad.fault = fault;
        let run = catch_unwind(AssertUnwindSafe(|| drive(&mut e, &mut bad)));
        match run {
            Ok((bytes, error)) => {
                assert_eq!(error, Some(want), "{fault:?}");
                // What did leave is not a job a printer would finish.
                let mut printer = QlDecoder::new(ModelLimits::QL_800);
                let events = printer.push(&bytes).unwrap_or_default();
                assert!(!events.iter().any(|e| matches!(e, DecodedEvent::Page(_))));
            }
            Err(_) => assert_eq!(fault, F::Panic),
        }
        for _ in 0..16 {
            assert_eq!(e.next(&mut sound(), &mut [0; 512]), Err(want), "{fault:?}");
        }
        // Recovered: a new encoder prints the sound job.
        let (bytes, error) = drive(&mut encoder(), &mut sound());
        assert_eq!(error, None);
        assert_eq!(decode(&bytes).map(|p| p.len()), Some(1));
    }
}
