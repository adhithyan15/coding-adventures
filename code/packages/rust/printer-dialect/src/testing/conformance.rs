//! The dialect conformance kit (PRN03, "Properties"): what every printer
//! language must do, checked through the traits alone.
//!
//! A dialect's tests describe it once in a [`Fixture`] and call
//! [`check_dialect`]. The kit **fails closed**: a fixture that gives it
//! nothing to check is itself a [`Violation`] ([`Check::Fixture`]), and the
//! [`Passed`] summary counts what was really exercised.
//!
//! | check | says |
//! |---|---|
//! | DI-P1 | job bytes are the same for any output buffer sizes |
//! | DI-P2 | any chunking of a reply stream gives the same reports |
//! | DI-P3 | framing never consumes too much, and consumes on error |
//! | DI-P4 | `Command`/`PageEnd` boundaries fall only between commands |
//! | DI-P5 | no query in a phase the status model forbids; a round ends |
//! | Verdict | each sample reply means what the fixture says it means |
//! | Completion | completion is reported if and only if the model says so |
//! | Model | a reply from another model is said to be from another model |
//! | Refusal | jobs the printer cannot do are refused before a byte |
//! | Gate | the second opinion accepts the encoder and refuses damage |
//! | Source | a page that will not open, changes shape or loses a row stops the encoder |
//! | DI-P6 | a failed encoder repeats its error, a finished one stays finished |
//! | DI-P7 | a page with fewer or more rows than accepted is never ended |
//!
//! Source, DI-P6 and DI-P7 are probed on the first page and on the last, on
//! the first opening of the page and, with two copies, on its second. Rows
//! fail at the first, the middle and the last. On the last page and in the
//! second copy the fault must come after job bytes have left the encoder: an
//! encoder that starts the job again would print those bytes twice. A fixture
//! whose pages are too small for that to happen is refused.
//!
//! Each dialect's tests also wrap it in deliberately broken versions and
//! assert which check rejects each (the negative controls).

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use command_stream::validate::{JobSummary, JobValidator};
use print_raster::{Raster, RasterSpec, RowSource};
use printer_model::testing::ScriptedJob;
use printer_model::{
    Completion, DeviceIdentity, DeviceJob, JobSourceError, JobTag, JobTicket, PageData,
};

use crate::{
    Boundary, Emit, EncodeError, Expectations, JobEncoder, JobHeader, JobPhase, ModelMatch, Report,
    ResolvedMedia, StreamDialect, ValidatorFactory, Verdict, MIN_CHUNK,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Check {
    Fixture,
    DiP1,
    DiP2,
    DiP3,
    DiP4,
    DiP5,
    Verdict,
    Completion,
    Model,
    Refusal,
    Gate,
    Source,
    DiP6,
    DiP7,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Violation {
    pub check: Check,
    pub detail: &'static str,
}

/// How often a failed or finished encoder is asked again. One that holds for
/// a few calls and then starts over must not pass.
const LATER_CALLS: usize = 16;

/// The gate's verdict on a whole job: its summary if it accepts the bytes.
fn judged<V: ValidatorFactory>(gate: &V, expect: &Expectations, job: &[u8]) -> Option<JobSummary> {
    let mut v = gate.for_job(expect).ok()?;
    v.push(job).ok()?;
    v.finish().ok()
}

/// What the gate counted is what was expected, and it claims no media check
/// (the expectations name no loaded medium).
fn counts_match(summary: &JobSummary, expect: &Expectations) -> bool {
    summary.pages == expect.pages
        && expect
            .raster_lines
            .is_none_or(|n| n == summary.raster_lines)
        && !summary.media_checked
}

fn ends_page(boundary: Boundary, page: u32) -> bool {
    matches!(boundary, Boundary::PageEnd { page: p, .. } if p == page)
}

/// One reply's reports against contract 6. `probe` is a reply the fixture
/// says is a completion report.
fn completion_means(got: &[Report], probe: bool, reported: bool) -> Checked {
    let done = got
        .iter()
        .any(|r| matches!(r.verdict, Verdict::PageDone | Verdict::JobDone));
    ensure(
        !done || reported,
        Check::Completion,
        "done, where the status model reports no completion",
    )?;
    ensure(
        !probe || (got.len() == 1 && done == reported),
        Check::Completion,
        "a completion reply means something else",
    )
}

/// What was exercised, so that a test can see that the pass was not empty.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Passed {
    pub job_bytes: usize,
    pub boundaries: usize,
    pub samples: usize,
    pub refusals: usize,
}

/// The "page done" and "job done" replies a printer can send. The kit
/// requires each to mean that under [`Completion::Reported`] and never
/// otherwise.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CompletionReplies {
    /// Every such reply. An empty list is refused.
    Sends(Vec<Vec<u8>>),
    /// The fixture states that the printer has no such reply, so there is
    /// nothing to probe. Refused under [`Completion::Reported`].
    PrinterHasNone,
}

/// One dialect, described for the kit.
pub struct Fixture<D: StreamDialect, V> {
    /// A dialect in its initial state.
    pub make: fn() -> D,
    pub gate: V,
    pub identity: DeviceIdentity,
    /// The medium the sample pages are for.
    pub media: ResolvedMedia,
    /// Two or more pages the dialect accepts.
    pub pages: Vec<Raster>,
    /// A page shape the dialect must refuse (too wide, say).
    pub refused_page: RasterSpec,
    /// Replies the printer really sends, with their meaning. Must include an
    /// error, and a completion if the status model reports one.
    pub replies: Vec<(Vec<u8>, Verdict)>,
    /// The printer's completion replies, whether or not the status model
    /// says they are reported.
    pub completion_replies: CompletionReplies,
    /// A well-formed reply from a different model.
    pub other_model: Vec<u8>,
    /// Where each command of a job ends, by a decoder of the fixture's own.
    pub command_ends: fn(&[u8]) -> Option<Vec<usize>>,
}

type Checked = Result<(), Violation>;

/// A whole encoded job.
struct Encoded {
    bytes: Vec<u8>,
    /// Each chunk's end offset and what the encoder claimed about it.
    ends: Vec<(usize, Boundary)>,
    expect: Expectations,
}

fn ensure(ok: bool, check: Check, detail: &'static str) -> Checked {
    if ok {
        Ok(())
    } else {
        Err(Violation { check, detail })
    }
}

const fn violation(check: Check, detail: &'static str) -> Violation {
    Violation { check, detail }
}

/// What goes wrong with one page of an otherwise sound job.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The page is one row taller than the one accepted.
    Reshaped,
    /// The page cannot be opened.
    OpenFails,
    /// A row cannot be read; a later read would go on after it.
    RowFails(RowAt),
    /// The source ends at this row, short of the declared height.
    EndsEarly(RowAt),
    /// The source has one row more than it declared.
    ExtraRow,
}

/// Which row of a page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowAt {
    First,
    Middle,
    Last,
}

impl RowAt {
    /// The fixture's pages have at least two rows.
    fn index(self, rows: usize) -> usize {
        match self {
            RowAt::First => 0,
            RowAt::Middle => rows / 2,
            RowAt::Last => rows - 1,
        }
    }
}

/// In this order: a whole page first, then faults inside one.
const FAULTS: [Fault; 9] = [
    Fault::Reshaped,
    Fault::OpenFails,
    Fault::RowFails(RowAt::First),
    Fault::RowFails(RowAt::Middle),
    Fault::RowFails(RowAt::Last),
    Fault::EndsEarly(RowAt::First),
    Fault::EndsEarly(RowAt::Middle),
    Fault::EndsEarly(RowAt::Last),
    Fault::ExtraRow,
];

struct Faulty {
    inner: ScriptedJob,
    pages: Vec<Raster>,
    page: u32,
    fault: Fault,
    /// Openings of that page that are still to go well.
    sound: u32,
}

impl DeviceJob for Faulty {
    fn tag(&self) -> &JobTag {
        self.inner.tag()
    }
    fn page_count(&self) -> u32 {
        self.inner.page_count()
    }
    fn open_page(&mut self, index: u32) -> Result<PageData, JobSourceError> {
        if index != self.page {
            return self.inner.open_page(index);
        }
        if let Some(left) = self.sound.checked_sub(1) {
            self.sound = left;
            return self.inner.open_page(index);
        }
        if self.fault == Fault::OpenFails {
            return Err(JobSourceError::Unavailable);
        }
        let page = self
            .pages
            .get(index as usize)
            .ok_or(JobSourceError::NoSuchPage)?;
        let mut spec = page.spec();
        let mut rows: Vec<Vec<u8>> = (0..spec.height)
            .filter_map(|y| page.row(y).map(<[u8]>::to_vec))
            .collect();
        let middle = rows.len() / 2;
        let height = rows.len();
        if matches!(self.fault, Fault::Reshaped | Fault::ExtraRow) {
            rows.push(rows[middle].clone());
        }
        if self.fault == Fault::Reshaped {
            spec.height += 1;
        }
        Ok(PageData::Rows(Box::new(Rows {
            spec,
            rows,
            at: 0,
            fails_at: match self.fault {
                Fault::RowFails(at) => Some(at.index(height)),
                _ => None,
            },
            ends_at: match self.fault {
                Fault::EndsEarly(at) => Some(at.index(height)),
                _ => None,
            },
        })))
    }
}

struct Rows {
    spec: RasterSpec,
    rows: Vec<Vec<u8>>,
    at: usize,
    /// Fails once, before giving this row.
    fails_at: Option<usize>,
    ends_at: Option<usize>,
}

impl RowSource for Rows {
    fn spec(&self) -> RasterSpec {
        self.spec
    }
    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, print_raster::RasterError> {
        if self.fails_at == Some(self.at) {
            self.fails_at = None;
            return Err(print_raster::RasterError::AllocationFailed);
        }
        let row = self.rows.get(self.at);
        let Some(row) = row.filter(|_| self.ends_at != Some(self.at)) else {
            return Ok(false);
        };
        let n = row.len().min(out.len());
        out[..n].copy_from_slice(&row[..n]);
        self.at += 1;
        Ok(true)
    }
}

impl<D: StreamDialect, V: ValidatorFactory> Fixture<D, V> {
    fn job(&self) -> ScriptedJob {
        let tag = JobTag::new("conformance").unwrap_or_else(|_| unreachable!("a fixed tag"));
        ScriptedJob::new(tag, self.pages.clone())
    }

    fn specs(&self) -> Vec<RasterSpec> {
        self.pages.iter().map(Raster::spec).collect()
    }

    fn begin(
        &self,
        specs: &[RasterSpec],
        ticket: &JobTicket,
    ) -> Result<(D::Encoder, Expectations), crate::DialectError> {
        let job = self.job();
        let header = JobHeader {
            tag: job.tag(),
            page_count: specs.len() as u32,
            page_specs: specs,
        };
        let mut dialect = (self.make)();
        let encoder = dialect.begin_job(&header, &self.media, ticket)?;
        Ok((encoder, dialect.expectations(&header, &self.media, ticket)))
    }

    /// The whole job with buffers of the given sizes.
    fn encode(&self, ticket: &JobTicket, sizes: &[usize]) -> Result<Encoded, Violation> {
        let (mut encoder, expect) = self
            .begin(&self.specs(), ticket)
            .map_err(|_| violation(Check::Fixture, "the sample job was refused"))?;
        let mut job = self.job();
        let (mut all, mut ends) = (Vec::new(), Vec::new());
        for call in 0..100_000 {
            let size = sizes[call % sizes.len()];
            let mut out = vec![0; size];
            match encoder
                .next(&mut job, &mut out)
                .map_err(|_| violation(Check::DiP1, "the encoder failed on a sound job"))?
            {
                Emit::Bytes { len, boundary } => {
                    let bytes = out
                        .get(..len)
                        .filter(|b| !b.is_empty())
                        .ok_or(violation(Check::DiP1, "an empty or overlong chunk"))?;
                    all.extend_from_slice(bytes);
                    ends.push((all.len(), boundary));
                }
                Emit::Done => {
                    for _ in 0..LATER_CALLS {
                        ensure(
                            encoder.next(&mut job, &mut out) == Ok(Emit::Done),
                            Check::DiP6,
                            "a finished encoder wrote again",
                        )?;
                    }
                    return Ok(Encoded {
                        bytes: all,
                        ends,
                        expect,
                    });
                }
            }
        }
        Err(violation(Check::DiP1, "the encoder never finished"))
    }

    /// Frames a stream delivered `chunk` bytes at a time, as the engine does.
    fn reports(&self, stream: &[u8], chunk: usize) -> Result<Vec<Report>, Violation> {
        self.reports_in(stream, chunk, JobPhase::Preflight)
    }

    fn reports_in(
        &self,
        stream: &[u8],
        chunk: usize,
        phase: JobPhase,
    ) -> Result<Vec<Report>, Violation> {
        let mut dialect = (self.make)();
        let mut held: Vec<u8> = Vec::new();
        let mut reports = Vec::new();
        for piece in stream.chunks(chunk.max(1)) {
            held.extend_from_slice(piece);
            loop {
                let framed = dialect.frame_status(&held);
                ensure(
                    framed.consumed <= held.len(),
                    Check::DiP3,
                    "consumed more than it was given",
                )?;
                match framed.frame {
                    Some(Ok(frame)) => reports.push(dialect.interpret(&frame, phase)),
                    Some(Err(_)) => ensure(
                        framed.consumed >= 1,
                        Check::DiP3,
                        "an error consumed nothing",
                    )?,
                    None => {}
                }
                if framed.consumed == 0 {
                    break;
                }
                held.drain(..framed.consumed);
            }
        }
        Ok(reports)
    }

    fn check_encoding(&self, passed: &mut Passed) -> Checked {
        let ticket = JobTicket {
            copies: 2,
            ..JobTicket::default()
        };
        let Encoded {
            bytes,
            ends,
            expect,
        } = self.encode(&ticket, &[MIN_CHUNK])?;
        for sizes in [
            &[MIN_CHUNK + 1, 4096, 700][..],
            &[1 << 16][..],
            &[MIN_CHUNK, 513][..],
        ] {
            let again = self.encode(&ticket, sizes)?;
            ensure(
                again.bytes == bytes,
                Check::DiP1,
                "bytes depend on buffer sizes",
            )?;
            self.boundaries(&again.bytes, &again.ends, passed)?;
        }
        self.boundaries(&bytes, &ends, passed)?;
        passed.job_bytes = bytes.len();
        ensure(
            expect.pages == self.pages.len() as u32 * 2,
            Check::Gate,
            "expected pages are not pages times copies",
        )?;

        ensure(
            expect.loaded_width_mm.is_none(),
            Check::Gate,
            "the dialect says what is loaded, which only the device may",
        )?;
        // The second opinion accepts exactly this job.
        let judge = |job: &[u8]| judged(&self.gate, &expect, job);
        let summary = judge(&bytes).ok_or(violation(Check::Gate, "the gate refuses the job"))?;
        ensure(
            counts_match(&summary, &expect),
            Check::Gate,
            "the gate counts something else",
        )?;
        // It holds the job to the expected pages, not to what the job says.
        // (Lines are not required here: not every gate counts them.)
        let other = Expectations {
            pages: expect.pages + 1,
            ..expect
        };
        ensure(
            judged(&self.gate, &other, &bytes).is_none(),
            Check::Gate,
            "the gate accepts a job with other than the expected pages",
        )?;
        let mut short = bytes.clone();
        short.pop();
        let mut long = bytes.clone();
        long.push(0x5A);
        let mut head = bytes.clone();
        head[0] ^= 0xFF;
        for damaged in [short, long, head] {
            ensure(
                judge(&damaged).is_none(),
                Check::Gate,
                "the gate accepts a damaged job",
            )?;
        }
        Ok(())
    }

    fn boundaries(&self, bytes: &[u8], ends: &[(usize, Boundary)], passed: &mut Passed) -> Checked {
        let commands =
            (self.command_ends)(bytes).ok_or(violation(Check::DiP4, "the job does not decode"))?;
        let mut pages = 0;
        for &(at, boundary) in ends {
            if boundary == Boundary::MidCommand {
                continue;
            }
            ensure(
                commands.contains(&at),
                Check::DiP4,
                "a boundary falls inside a command",
            )?;
            passed.boundaries += 1;
            pages += usize::from(matches!(boundary, Boundary::PageEnd { .. }));
        }
        ensure(
            pages == self.pages.len() * 2,
            Check::DiP4,
            "not one page end per page and copy",
        )
    }

    fn check_framing(&self, passed: &mut Passed) -> Checked {
        // Every truncation waits or is refused; it is never a reply.
        for (reply, _) in &self.replies {
            for end in 0..reply.len() {
                ensure(
                    self.reports(&reply[..end], reply.len())?.is_empty(),
                    Check::DiP3,
                    "a truncated reply was believed",
                )?;
            }
        }
        let mut stream = Vec::new();
        for (i, (reply, _)) in self.replies.iter().enumerate() {
            // Junk, and a reply cut short, between some of them.
            if i % 2 == 0 {
                stream.extend_from_slice(&[0x55, 0x00, 0xFF]);
            }
            stream.extend_from_slice(reply);
        }
        let whole = self.reports(&stream, stream.len())?;
        ensure(
            whole.len() >= self.replies.len(),
            Check::DiP2,
            "replies were lost among junk",
        )?;
        for chunk in [1, 2, 3, 5, 7, 11, 31, 33] {
            ensure(
                self.reports(&stream, chunk)? == whole,
                Check::DiP2,
                "chunking changed the reports",
            )?;
        }
        // Junk alone, of every byte value, must be consumed and end.
        for byte in 0..=255u8 {
            self.reports(&[byte; 64], 64)?;
        }
        for (reply, want) in &self.replies {
            let got = self.reports(reply, 1)?;
            ensure(
                matches!(got.as_slice(), [report] if report.verdict == *want),
                Check::Verdict,
                "a sample reply means something else",
            )?;
            ensure(
                got.iter().all(|report| report.model != ModelMatch::Other),
                Check::Model,
                "the expected model is refused",
            )?;
            passed.samples += 1;
        }
        let other = self.reports(&self.other_model, self.other_model.len())?;
        ensure(
            other.len() == 1 && other[0].model == ModelMatch::Other,
            Check::Model,
            "another model's reply is not told apart",
        )
    }

    fn check_status(&self) -> Checked {
        let mut dialect = (self.make)();
        let model = dialect.status_model(&self.identity);
        let phases = [
            (JobPhase::Idle, model.poll_idle),
            (JobPhase::Preflight, model.poll_idle),
            (JobPhase::Sending { page: 0 }, model.poll_busy),
            (
                JobPhase::Awaiting {
                    page: 0,
                    final_page: true,
                },
                model.poll_busy,
            ),
        ];
        let mut out = vec![0; MIN_CHUNK.max(1024)];
        for (phase, allowed) in phases {
            dialect.reset_framing();
            let mut asked = 0;
            while let Some(len) = dialect.status_request(&self.identity, phase, &mut out) {
                ensure(allowed, Check::DiP5, "a query in a forbidden phase")?;
                ensure(
                    len > 0 && len <= out.len(),
                    Check::DiP5,
                    "a bad query length",
                )?;
                asked += 1;
                ensure(asked <= 8, Check::DiP5, "a query round that never ends")?;
            }
            ensure(
                !allowed || asked > 0,
                Check::DiP5,
                "no query where the model says to ask",
            )?;
        }

        let reported = self
            .replies
            .iter()
            .any(|(_, v)| matches!(v, Verdict::PageDone | Verdict::JobDone));
        ensure(
            reported == (model.completion == Completion::Reported),
            Check::Completion,
            "completion replies do not match the status model",
        )?;
        self.check_completion(model.completion == Completion::Reported)?;
        let busy = self.replies.iter().any(|(_, v)| *v == Verdict::Busy);
        ensure(
            !dialect.completion_needs_busy() || busy,
            Check::Completion,
            "completion needs a busy report the printer never sends",
        )?;
        ensure(
            dialect.completion_needs_busy() || !busy || model.completion != Completion::Reported,
            Check::Completion,
            "the printer says busy, yet completion does not wait for it",
        )?;
        ensure(
            self.replies.iter().any(|(_, v)| *v == Verdict::Error),
            Check::Fixture,
            "the fixture has no error reply",
        )
    }

    /// PRN03 contract 6, probed with the printer's own completion replies in
    /// every phase: only a reported completion confirms a job by itself.
    fn check_completion(&self, reported: bool) -> Checked {
        let probes: &[Vec<u8>] = match &self.completion_replies {
            CompletionReplies::Sends(all) => {
                ensure(
                    !all.is_empty(),
                    Check::Completion,
                    "no completion reply to probe",
                )?;
                all
            }
            CompletionReplies::PrinterHasNone => {
                ensure(
                    !reported,
                    Check::Completion,
                    "completion is reported, by no reply",
                )?;
                &[]
            }
        };
        let phases = [
            JobPhase::Idle,
            JobPhase::Preflight,
            JobPhase::Sending { page: 0 },
            JobPhase::Awaiting {
                page: 0,
                final_page: true,
            },
        ];
        let samples = self.replies.iter().map(|(reply, _)| reply);
        for phase in phases {
            for (probe, reply) in
                (probes.iter().map(|r| (true, r))).chain(samples.clone().map(|r| (false, r)))
            {
                let got = self.reports_in(reply, reply.len(), phase)?;
                completion_means(&got, probe, reported)?;
            }
        }
        Ok(())
    }

    fn check_refusals(&self, passed: &mut Passed) -> Checked {
        let specs = self.specs();
        let no_copies = JobTicket {
            copies: 0,
            ..JobTicket::default()
        };
        let bad: [(&[RasterSpec], JobTicket); 3] = [
            (&[], JobTicket::default()),
            (&specs, no_copies),
            (
                core::slice::from_ref(&self.refused_page),
                JobTicket::default(),
            ),
        ];
        for (specs, ticket) in bad {
            ensure(
                self.begin(specs, &ticket).is_err(),
                Check::Refusal,
                "a job the printer cannot do was accepted",
            )?;
            passed.refusals += 1;
        }
        Ok(())
    }

    /// Every fault on the first page and on the last, in the first copy and
    /// in the second.
    fn check_source(&self) -> Checked {
        ensure(
            self.pages.iter().all(|page| page.spec().height >= 2),
            Check::Fixture,
            "a page is too short to fail in the middle",
        )?;
        let last = self.pages.len() as u32 - 1;
        for copies in [1, 2] {
            for page in [0, last] {
                for fault in FAULTS {
                    self.check_fault(page, fault, copies)?;
                }
            }
        }
        Ok(())
    }

    /// One encoder, one fault, on the page's last opening of `copies`: it
    /// must stop without ending that copy of the page, and then stay stopped
    /// with the same error.
    fn check_fault(&self, page: u32, fault: Fault, copies: u16) -> Checked {
        let mid_job = copies > 1 || page > 0;
        let check = match fault {
            Fault::EndsEarly(_) | Fault::ExtraRow => Check::DiP7,
            Fault::Reshaped | Fault::OpenFails | Fault::RowFails(_) => Check::Source,
        };
        let (mut encoder, expect) = self
            .begin(
                &self.specs(),
                &JobTicket {
                    copies,
                    ..JobTicket::default()
                },
            )
            .map_err(|_| violation(Check::Fixture, "the sample job was refused"))?;
        let mut job = Faulty {
            inner: self.job(),
            pages: self.pages.clone(),
            page,
            fault,
            sound: u32::from(copies) - 1,
        };
        let mut ended = 0;
        let mut out = vec![0; MIN_CHUNK];
        let mut sent = Vec::new();
        let mut first = None;
        for _ in 0..100_000 {
            match encoder.next(&mut job, &mut out) {
                Ok(Emit::Bytes { len, boundary }) => {
                    ended += u16::from(ends_page(boundary, page));
                    ensure(ended < copies, check, "a faulty page was ended")?;
                    let bytes = out
                        .get(..len)
                        .ok_or(violation(check, "an overlong chunk"))?;
                    sent.extend_from_slice(bytes);
                }
                Err(error @ (EncodeError::SpecChanged | EncodeError::Source(_))) => {
                    first = Some(error);
                    break;
                }
                Ok(Emit::Done) | Err(EncodeError::BufferTooSmall) => break,
            }
        }
        let first = first.ok_or(violation(check, "a faulty page was encoded anyway"))?;
        ensure(
            !mid_job || !sent.is_empty(),
            Check::Fixture,
            "no byte was written before the fault; give larger pages",
        )?;
        ensure(
            judged(&self.gate, &expect, &sent).is_none(),
            check,
            "the bytes before the failure are a whole job",
        )?;
        // Later calls, with the faulty job and with a sound one.
        let mut sound = self.job();
        let sizes = [MIN_CHUNK, 4096, MIN_CHUNK, 1 << 16];
        for (call, size) in sizes.into_iter().cycle().take(LATER_CALLS).enumerate() {
            let mut out = vec![0; size];
            let again = if call % 2 == 0 {
                encoder.next(&mut sound, &mut out)
            } else {
                encoder.next(&mut job, &mut out)
            };
            ensure(
                again == Err(first),
                Check::DiP6,
                "a failed encoder carried on or changed its error",
            )?;
        }
        Ok(())
    }
}

/// Runs every check. `Ok` carries the counts of what was exercised.
pub fn check_dialect<D: StreamDialect, V: ValidatorFactory>(
    fixture: &Fixture<D, V>,
) -> Result<Passed, Violation> {
    let mut passed = Passed::default();
    ensure(
        fixture.pages.len() >= 2 && fixture.replies.len() >= 2,
        Check::Fixture,
        "too little to check",
    )?;
    fixture.check_status()?;
    fixture.check_framing(&mut passed)?;
    fixture.check_refusals(&mut passed)?;
    fixture.check_encoding(&mut passed)?;
    fixture.check_source()?;
    Ok(passed)
}
