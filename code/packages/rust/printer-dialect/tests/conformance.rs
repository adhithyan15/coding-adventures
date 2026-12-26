//! The kit on the toy dialect under each status model, and its negative
//! controls: one deliberately broken dialect (or gate) per check, each of
//! which the kit must reject, naming that check.

use std::cell::Cell;
use std::rc::Rc;

use command_stream::validate::{JobSummary, JobValidator, ValidationError};
use print_raster::{Raster, RasterError, RasterLimits, RasterSpec, RowSource};
use printer_dialect::testing::conformance::{check_dialect, Check, CompletionReplies, Fixture};
use printer_dialect::testing::drain_encoder;
use printer_dialect::testing::toy::*;
use printer_dialect::*;
use printer_model::testing::ScriptedJob;
use printer_model::{
    BoundedText, Completion, DeviceAddress, DeviceIdentity, DeviceJob, JobSourceError, JobTag,
    JobTicket, PageData, PrinterCapabilities, StatusModel,
};

fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("2-1"),
    })
}

fn page(height: u32) -> Raster {
    Raster::new(
        RasterSpec::mono(TOY_WIDTH_PX, height, TOY_DPI),
        RasterLimits::DEFAULT,
    )
    .unwrap()
}

fn media() -> ResolvedMedia {
    ToyDialect::default()
        .capabilities(&identity())
        .media
        .resolved
        .remove(0)
}

fn reply(event: u8, errors: u8) -> Vec<u8> {
    toy_reply(TOY_MODEL, event, errors, TOY_WIDTH_MM).to_vec()
}

fn replies(completion: Completion) -> Vec<(Vec<u8>, Verdict)> {
    let mut all = vec![
        (reply(event::CONTINUE, 0), Verdict::Continue),
        (reply(event::CONTINUE, COOLING), Verdict::Continue),
        (reply(event::IDLE, 0), Verdict::Idle),
        (reply(event::ERROR, 0), Verdict::Error),
        (reply(event::CONTINUE, COVER_OPEN), Verdict::Error),
        (reply(event::PAGE_DONE, MEDIA_OUT), Verdict::Error),
        (reply(event::CONTINUE, MEDIA_JAM), Verdict::Error),
        (reply(event::HOLD, COVER_OPEN), Verdict::Hold),
        (reply(event::EXTEND, 0), Verdict::Extend),
        (reply(event::LOST, 0), Verdict::Lost),
    ];
    if completion == Completion::Reported {
        all.extend([
            (reply(event::BUSY, 0), Verdict::Busy),
            (reply(event::PAGE_DONE, 0), Verdict::PageDone),
            (reply(event::READY, 0), Verdict::ReadyForNext),
            (reply(event::JOB_DONE, 0), Verdict::JobDone),
        ]);
    }
    all
}

fn fixture<D: StreamDialect, V: ValidatorFactory>(
    make: fn() -> D,
    gate: V,
    completion: Completion,
) -> Fixture<D, V> {
    Fixture {
        make,
        gate,
        identity: identity(),
        media: media(),
        pages: vec![page(40), page(7)],
        refused_page: RasterSpec::mono(TOY_WIDTH_PX + 1, 8, TOY_DPI),
        replies: replies(completion),
        completion_replies: CompletionReplies::Sends(vec![
            reply(event::PAGE_DONE, 0),
            reply(event::JOB_DONE, 0),
        ]),
        other_model: toy_reply(TOY_MODEL + 1, event::CONTINUE, 0, TOY_WIDTH_MM).to_vec(),
        command_ends: toy_command_ends,
    }
}

fn unreported() -> ToyDialect {
    ToyDialect::new(StatusModel {
        completion: Completion::None,
        ..ToyDialect::REPORTED
    })
}

fn silent_when_idle() -> ToyDialect {
    ToyDialect::new(StatusModel {
        poll_idle: false,
        poll_busy: true,
        ..ToyDialect::REPORTED
    })
}

#[test]
fn the_toy_dialect_passes_under_every_status_model() {
    let results = [
        check_dialect(&fixture(ToyDialect::default, ToyGate, Completion::Reported)),
        check_dialect(&fixture(unreported, ToyGate, Completion::None)),
        check_dialect(&fixture(silent_when_idle, ToyGate, Completion::Reported)),
    ];
    for result in results {
        let passed = result.unwrap();
        assert!(
            passed.job_bytes > 2_000 && passed.boundaries > 8 && passed.refusals == 3,
            "{passed:?}"
        );
    }
}

// ── Broken dialects ────────────────────────────────────────────────────────

const CHUNK_DEPENDENT: u8 = 1;
const WHOLE_READS_ONLY: u8 = 2;
const STUCK_ON_JUNK: u8 = 3;
const OVERCONSUMES: u8 = 4;
const DISHONEST_BOUNDARY: u8 = 5;
const ASKS_WHILE_PRINTING: u8 = 6;
const ENDLESS_ROUND: u8 = 7;
const NEVER_ASKS: u8 = 8;
const HOLD_IS_CONTINUE: u8 = 9;
const NO_COMPLETION: u8 = 10;
const ANY_MODEL: u8 = 11;
const ACCEPTS_ANYTHING: u8 = 12;
const IGNORES_CHANGE: u8 = 13;
const MISCOUNTS_COPIES: u8 = 14;
const BELIEVES_TRUNCATED: u8 = 15;
const DENIES_COMPLETION: u8 = 16;
const REFUSES_OWN_MODEL: u8 = 17;
const RESUMES_AFTER_ERROR: u8 = 18;
const WRITES_AFTER_DONE: u8 = 19;
const REFUSES_SAMPLE: u8 = 20;
const FAILS_SOUND_JOB: u8 = 21;
const NEVER_FINISHES: u8 = 22;
const SPLITS_HONESTLY: u8 = 23;
const EMPTY_QUERY: u8 = 24;
const OVERLONG_QUERY: u8 = 25;
const PRINTS_CHANGED_PAGE: u8 = 26;
const RESTARTS_AFTER_ERROR: u8 = 27;
const STICKS_ON_OPEN_ONLY: u8 = 28;
const RESUMES_PAST_DROPPED_ROW: u8 = 29;
const PADS_SHORT_PAGES: u8 = 30;
const DROPS_LEFTOVER_ROWS: u8 = 31;
const ENDS_THE_PAGE_THEN_FAILS: u8 = 32;
const FINISHES_THE_JOB_THEN_FAILS: u8 = 33;
const CHANGES_ITS_ERROR: u8 = 34;
const READS_THE_WHOLE_JOB_FIRST: u8 = 35;
const CLAIMS_COMPLETION_UNREPORTED: u8 = 36;
const CLAIMS_LOADED_WIDTH: u8 = 37;
const STICKS_FOR_FOUR_CALLS: u8 = 38;
const RESTARTS_IN_THE_SECOND_COPY: u8 = 39;
const PADS_A_LOST_LAST_ROW: u8 = 40;
const PADS_AN_EMPTY_PAGE: u8 = 41;
const NEEDS_NO_BUSY_REPORT: u8 = 42;
const DONE_ONLY_WHILE_AWAITING: u8 = 43;
const RESTARTS_AFTER_A_FIRST_ROW_ERROR: u8 = 44;
const RESTARTS_AFTER_A_MIDDLE_ROW_ERROR: u8 = 45;
const RESTARTS_AFTER_A_LAST_ROW_ERROR: u8 = 46;
const PADS_A_PAGE_CUT_AT_THE_MIDDLE: u8 = 47;
const WRITES_ON_THE_FOURTH_CALL_AFTER_DONE: u8 = 48;
const RESTARTS_AFTER_AN_OPEN_FAILURE: u8 = 49;
const RESTARTS_IN_THE_FIRST_COPY: u8 = 50;
const IDLE_IS_PAGE_DONE_WHILE_AWAITING: u8 = 51;
const IDLE_IS_JOB_DONE_WHILE_AWAITING: u8 = 52;
const OVERLONG_BEFORE_FAILING: u8 = 53;

/// The toy dialect with one thing wrong.
struct Broken<const FLAW: u8>(ToyDialect);

fn broken<const FLAW: u8>() -> Broken<FLAW> {
    Broken(ToyDialect::default())
}

/// What [`Watch`] saw go wrong with the source.
#[derive(Default)]
struct Seen {
    open_failed: Cell<bool>,
    /// `open_page` itself returned an error.
    open_errored: Cell<bool>,
    row_dropped: Cell<bool>,
    /// The row that could not be read, and the height of its page.
    row_failed: Cell<Option<(u32, u32)>>,
}

/// The job as a broken encoder sees it.
struct Watch<'a, const FLAW: u8> {
    job: &'a mut dyn DeviceJob,
    specs: &'a [RasterSpec],
    seen: Rc<Seen>,
}

impl<const FLAW: u8> DeviceJob for Watch<'_, FLAW> {
    fn tag(&self) -> &JobTag {
        self.job.tag()
    }
    fn page_count(&self) -> u32 {
        self.job.page_count()
    }
    fn open_page(&mut self, index: u32) -> Result<PageData, JobSourceError> {
        let page = self.job.open_page(index);
        match page {
            Ok(PageData::Rows(rows)) => {
                if self.specs.get(index as usize) != Some(&rows.spec()) {
                    self.seen.open_failed.set(true);
                }
                Ok(PageData::Rows(Box::new(WatchRows::<FLAW> {
                    left: rows.spec().height,
                    padding: false,
                    rows,
                    seen: self.seen.clone(),
                })))
            }
            other => {
                self.seen.open_errored.set(other.is_err());
                self.seen.open_failed.set(true);
                other
            }
        }
    }
}

struct WatchRows<const FLAW: u8> {
    /// Rows still owed by the declared height.
    left: u32,
    /// The source gave no row at all, and blank ones stand in.
    padding: bool,
    rows: Box<dyn RowSource>,
    seen: Rc<Seen>,
}

impl<const FLAW: u8> RowSource for WatchRows<FLAW> {
    fn spec(&self) -> RasterSpec {
        self.rows.spec()
    }
    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError> {
        if FLAW == DROPS_LEFTOVER_ROWS && self.left == 0 {
            return Ok(false);
        }
        let got = self.rows.next_row(out);
        if FLAW == PADS_SHORT_PAGES && got == Ok(false) && self.left > 0 {
            self.left -= 1;
            return Ok(true);
        }
        let height = self.rows.spec().height;
        let row = height - self.left;
        if got.is_err() {
            self.seen.row_failed.set(Some((row, height)));
        }
        self.padding |= (FLAW == PADS_AN_EMPTY_PAGE && got == Ok(false) && row == 0)
            || (FLAW == PADS_A_PAGE_CUT_AT_THE_MIDDLE && got == Ok(false) && row == height / 2);
        if (FLAW == PADS_A_LOST_LAST_ROW && got == Ok(false) && self.left == 1)
            || (self.padding && self.left > 0)
        {
            out.fill(0);
            self.left -= 1;
            return Ok(true);
        }
        self.left = self.left.saturating_sub(1);
        if FLAW == RESUMES_PAST_DROPPED_ROW && got.is_err() {
            self.seen.row_dropped.set(true);
            return self.rows.next_row(out);
        }
        got
    }
}

/// Opens every page and reads every row before the first byte.
fn read_all(job: &mut dyn DeviceJob, specs: &[RasterSpec]) -> Result<(), EncodeError> {
    for (page, spec) in (0..).zip(specs) {
        let PageData::Rows(mut rows) = job.open_page(page).map_err(EncodeError::Source)? else {
            return Err(EncodeError::SpecChanged);
        };
        let mut row = vec![0; spec.row_bytes().expect("accepted")];
        let mut given = 0;
        loop {
            match rows.next_row(&mut row) {
                Ok(true) => given += 1,
                Ok(false) => break,
                Err(_) => return Err(EncodeError::Source(JobSourceError::Unavailable)),
            }
        }
        if rows.spec() != *spec || given != spec.height {
            return Err(EncodeError::Source(JobSourceError::Unavailable));
        }
    }
    Ok(())
}

struct BrokenEncoder<const FLAW: u8> {
    inner: ToyEncoder,
    /// What it takes to start the job again.
    specs: Vec<RasterSpec>,
    ticket: JobTicket,
    seen: Rc<Seen>,
    /// An error kept for the next call, after bytes that should not be.
    owed: Option<EncodeError>,
    /// Job bytes handed out so far.
    sent: usize,
    /// A byte held back, to cut a command in two without losing it.
    held: Option<u8>,
    failed: bool,
    done: bool,
    /// The error being repeated, and how often it has been.
    latched: Option<(EncodeError, u32)>,
    /// Page ends written so far.
    ends: usize,
    /// Calls made since the job was finished.
    after_done: u32,
}

impl<const FLAW: u8> BrokenEncoder<FLAW> {
    /// Forgets everything and writes the job from the start.
    fn restart(&mut self, tag: JobTag) {
        let header = JobHeader {
            tag: &tag,
            page_count: self.specs.len() as u32,
            page_specs: &self.specs,
        };
        self.inner = ToyDialect::default()
            .begin_job(&header, &media(), &self.ticket)
            .expect("accepted before");
    }
}

impl<const FLAW: u8> JobEncoder for BrokenEncoder<FLAW> {
    fn next(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        if let Some(byte) = self.held.take() {
            out[0] = byte;
            return Ok(Emit::Bytes {
                len: 1,
                boundary: Boundary::Command,
            });
        }
        if FLAW == FAILS_SOUND_JOB {
            return Err(EncodeError::SpecChanged);
        }
        if FLAW == NEVER_FINISHES {
            out[0] = 0;
            return Ok(Emit::Bytes {
                len: 1,
                boundary: Boundary::MidCommand,
            });
        }
        if FLAW == RESUMES_AFTER_ERROR && self.failed {
            return Ok(Emit::Done);
        }
        if FLAW == WRITES_AFTER_DONE && self.done {
            out[0] = 0;
            return Ok(Emit::Bytes {
                len: 1,
                boundary: Boundary::Command,
            });
        }
        if FLAW == WRITES_ON_THE_FOURTH_CALL_AFTER_DONE && self.done {
            self.after_done += 1;
            if self.after_done == 4 {
                out[0] = 0;
                return Ok(Emit::Bytes {
                    len: 1,
                    boundary: Boundary::Command,
                });
            }
        }
        if let Some(error) = self.owed.take() {
            return Err(error);
        }
        if FLAW == CHANGES_ITS_ERROR && self.failed {
            return Err(EncodeError::Source(JobSourceError::NoSuchPage));
        }
        if FLAW == READS_THE_WHOLE_JOB_FIRST && self.sent == 0 && !self.failed {
            if let Err(error) = read_all(job, &self.specs) {
                self.failed = true;
                self.owed = Some(error);
                return Err(error);
            }
        }
        if FLAW == READS_THE_WHOLE_JOB_FIRST && self.failed && self.sent == 0 {
            self.owed = None;
            return Err(EncodeError::Source(JobSourceError::Unavailable));
        }
        if let Some((error, repeats)) = self.latched.take() {
            if repeats < 4 {
                self.latched = Some((error, repeats + 1));
                return Err(error);
            }
            self.restart(*job.tag());
        }
        let size = out.len();
        let mut watched = Watch::<FLAW> {
            job: &mut *job,
            specs: &self.specs,
            seen: self.seen.clone(),
        };
        let mut got = self.inner.next(&mut watched, out);
        if FLAW == RESUMES_PAST_DROPPED_ROW && self.seen.row_dropped.replace(false) {
            // Says so once, then carries on with the row missing.
            return Err(EncodeError::Source(JobSourceError::Unavailable));
        }
        if got.is_err()
            && (FLAW == RESTARTS_AFTER_ERROR
                || (FLAW == STICKS_ON_OPEN_ONLY && !self.seen.open_failed.get()))
        {
            self.restart(*job.tag());
        }
        if let Some((row, height)) = self.seen.row_failed.take() {
            if (FLAW == RESTARTS_AFTER_A_FIRST_ROW_ERROR && row == 0)
                || (FLAW == RESTARTS_AFTER_A_MIDDLE_ROW_ERROR && row == height / 2)
                || (FLAW == RESTARTS_AFTER_A_LAST_ROW_ERROR && row == height - 1)
            {
                self.restart(*job.tag());
            }
        }
        if FLAW == RESTARTS_AFTER_AN_OPEN_FAILURE && self.seen.open_errored.replace(false) {
            self.restart(*job.tag());
        }
        if let Err(error) = got {
            if FLAW == RESTARTS_IN_THE_FIRST_COPY && self.ends < self.specs.len() {
                self.restart(*job.tag());
            }
            if FLAW == STICKS_FOR_FOUR_CALLS {
                self.latched = Some((error, 0));
            }
            if FLAW == RESTARTS_IN_THE_SECOND_COPY && self.ends >= self.specs.len() {
                self.restart(*job.tag());
            }
        }
        if let Ok(Emit::Bytes {
            boundary: Boundary::PageEnd { .. },
            ..
        }) = got
        {
            self.ends += 1;
        }
        let fresh = !self.failed;
        self.failed |= got.is_err();
        if let (Err(error), true) = (got, fresh) {
            // Closes the page, or the whole job, before owning up.
            if FLAW == OVERLONG_BEFORE_FAILING {
                self.owed = Some(error);
                return Ok(Emit::Bytes {
                    len: out.len() + 1,
                    boundary: Boundary::MidCommand,
                });
            }
            if FLAW == ENDS_THE_PAGE_THEN_FAILS {
                self.owed = Some(error);
                out[..5].copy_from_slice(&[0xA5, b'E', 1, 0, 0]);
                return Ok(Emit::Bytes {
                    len: 5,
                    boundary: Boundary::PageEnd { page: 0, copy: 0 },
                });
            }
            if FLAW == FINISHES_THE_JOB_THEN_FAILS {
                self.owed = Some(error);
                let tag = *job.tag();
                let header = JobHeader {
                    tag: &tag,
                    page_count: self.specs.len() as u32,
                    page_specs: &self.specs,
                };
                let mut again = ToyDialect::default()
                    .begin_job(&header, &media(), &self.ticket)
                    .expect("accepted before");
                let mut sound = ScriptedJob::new(tag, vec![page(40), page(7)]);
                let whole =
                    drain_encoder(&mut again, &mut sound, &[MIN_CHUNK]).expect("a sound job");
                // All of it at once, when the buffer is the kit's smallest.
                let rest = &whole[self.sent..];
                out[..MIN_CHUNK.min(rest.len())]
                    .copy_from_slice(&rest[..MIN_CHUNK.min(rest.len())]);
                return Ok(Emit::Bytes {
                    len: MIN_CHUNK.min(rest.len()),
                    boundary: Boundary::MidCommand,
                });
            }
        }
        self.done |= got == Ok(Emit::Done);
        if let Ok(Emit::Bytes { len, .. }) = got {
            self.sent += len;
        }
        if FLAW == PRINTS_CHANGED_PAGE && got.is_err() {
            // Copies the rows of whatever the page has become.
            if let Ok(PageData::Rows(mut rows)) = job.open_page(0) {
                let mut row = [0; 40];
                while matches!(rows.next_row(&mut row), Ok(true)) {}
                self.done = true;
                out[0] = row[0];
                return Ok(Emit::Bytes {
                    len: 1,
                    boundary: Boundary::Command,
                });
            }
        }
        if FLAW == PRINTS_CHANGED_PAGE && self.done {
            return Ok(Emit::Done);
        }
        match FLAW {
            IGNORES_CHANGE if got.is_err() => return Ok(Emit::Done),
            CHUNK_DEPENDENT => {
                if let Ok(Emit::Bytes { len, .. }) = &got {
                    if size > MIN_CHUNK {
                        out[len - 1] ^= 1;
                    }
                }
            }
            SPLITS_HONESTLY => {
                // The same cut, truthfully labelled: allowed.
                if let Ok(Emit::Bytes { len, boundary }) = &mut got {
                    if *boundary == Boundary::Command && *len > 1 {
                        *len -= 1;
                        self.held = Some(out[*len]);
                        *boundary = Boundary::MidCommand;
                    }
                }
            }
            DISHONEST_BOUNDARY => {
                // Claim a boundary after all but the last byte.
                if let Ok(Emit::Bytes { len, boundary }) = &mut got {
                    if *boundary == Boundary::Command && *len > 1 {
                        *len -= 1;
                        self.held = Some(out[*len]);
                    }
                }
            }
            _ => {}
        }
        got
    }
}

impl<const FLAW: u8> StreamDialect for Broken<FLAW> {
    type Frame = [u8; TOY_REPLY_BYTES];
    type Encoder = BrokenEncoder<FLAW>;

    fn name(&self) -> &'static str {
        "broken"
    }
    fn completion_needs_busy(&self) -> bool {
        ![
            IDLE_IS_PAGE_DONE_WHILE_AWAITING,
            IDLE_IS_JOB_DONE_WHILE_AWAITING,
            CLAIMS_COMPLETION_UNREPORTED,
            NEEDS_NO_BUSY_REPORT,
            DONE_ONLY_WHILE_AWAITING,
        ]
        .contains(&FLAW)
            && self.0.completion_needs_busy()
    }
    fn capabilities(&self, id: &DeviceIdentity) -> PrinterCapabilities {
        self.0.capabilities(id)
    }
    fn status_model(&self, id: &DeviceIdentity) -> StatusModel {
        let mut model = self.0.status_model(id);
        if [
            IDLE_IS_PAGE_DONE_WHILE_AWAITING,
            IDLE_IS_JOB_DONE_WHILE_AWAITING,
            DENIES_COMPLETION,
            CLAIMS_COMPLETION_UNREPORTED,
            DONE_ONLY_WHILE_AWAITING,
        ]
        .contains(&FLAW)
        {
            model.completion = Completion::None;
        }
        model
    }
    fn connect_bytes(&self, id: &DeviceIdentity) -> &[u8] {
        self.0.connect_bytes(id)
    }
    fn status_request(
        &mut self,
        id: &DeviceIdentity,
        phase: JobPhase,
        out: &mut [u8],
    ) -> Option<usize> {
        match FLAW {
            ASKS_WHILE_PRINTING => self.0.status_request(id, JobPhase::Idle, out),
            ENDLESS_ROUND => {
                self.0.reset_framing();
                self.0.status_request(id, phase, out)
            }
            NEVER_ASKS => None,
            EMPTY_QUERY => self.0.status_request(id, phase, out).map(|_| 0),
            OVERLONG_QUERY => self.0.status_request(id, phase, out).map(|_| out.len() + 1),
            _ => self.0.status_request(id, phase, out),
        }
    }
    fn reset_framing(&mut self) {
        self.0.reset_framing();
    }
    fn frame_status(&mut self, bytes: &[u8]) -> Framed<Self::Frame> {
        let mut framed = self.0.frame_status(bytes);
        match FLAW {
            WHOLE_READS_ONLY if framed.consumed == 0 => framed.consumed = bytes.len(),
            STUCK_ON_JUNK if matches!(framed.frame, Some(Err(_))) => framed.consumed = 0,
            OVERCONSUMES if !bytes.is_empty() => framed.consumed = bytes.len() + 1,
            BELIEVES_TRUNCATED if bytes.len() == TOY_REPLY_BYTES - 1 && bytes[0] == 0x5A => {
                let mut frame = [0; TOY_REPLY_BYTES];
                frame[..bytes.len()].copy_from_slice(bytes);
                framed = Framed {
                    consumed: bytes.len(),
                    frame: Some(Ok(frame)),
                };
            }
            _ => {}
        }
        framed
    }
    fn interpret(&mut self, frame: &Self::Frame, phase: JobPhase) -> Report {
        let mut report = self.0.interpret(frame, phase);
        if [
            IDLE_IS_PAGE_DONE_WHILE_AWAITING,
            IDLE_IS_JOB_DONE_WHILE_AWAITING,
        ]
        .contains(&FLAW)
        {
            // Honest about the completion replies, which the kit probes, and
            // wrong only about an ordinary "idle" or "continue".
            if matches!(report.verdict, Verdict::PageDone | Verdict::JobDone) {
                report.verdict = Verdict::Continue;
            } else if matches!(phase, JobPhase::Awaiting { .. })
                && [event::IDLE, event::CONTINUE].contains(&frame[2])
                && matches!(report.verdict, Verdict::Idle | Verdict::Continue)
            {
                report.verdict = if FLAW == IDLE_IS_PAGE_DONE_WHILE_AWAITING {
                    Verdict::PageDone
                } else {
                    Verdict::JobDone
                };
            }
        }
        match FLAW {
            HOLD_IS_CONTINUE if report.verdict == Verdict::Hold => {
                report.verdict = Verdict::Continue
            }
            NO_COMPLETION if matches!(report.verdict, Verdict::PageDone | Verdict::JobDone) => {
                report.verdict = Verdict::Continue
            }
            ANY_MODEL => report.model = ModelMatch::Expected,
            REFUSES_OWN_MODEL => report.model = ModelMatch::Other,
            DONE_ONLY_WHILE_AWAITING
                if !matches!(phase, JobPhase::Awaiting { .. })
                    && matches!(report.verdict, Verdict::PageDone | Verdict::JobDone) =>
            {
                report.verdict = Verdict::Continue
            }
            _ => {}
        }
        report
    }
    fn begin_job(
        &mut self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Result<Self::Encoder, DialectError> {
        if FLAW == REFUSES_SAMPLE {
            return Err(DialectError::UnsupportedMedia);
        }
        let inner = self.0.begin_job(header, media, ticket);
        let inner = match (FLAW, inner) {
            // Turns a refusal into some other job.
            (ACCEPTS_ANYTHING, Err(_)) => {
                let spec = [RasterSpec::mono(TOY_WIDTH_PX, 1, TOY_DPI)];
                let other = JobHeader {
                    tag: header.tag,
                    page_count: 1,
                    page_specs: &spec,
                };
                self.0.begin_job(&other, media, &JobTicket::default())?
            }
            (_, inner) => inner?,
        };
        Ok(BrokenEncoder {
            inner,
            specs: header.page_specs.to_vec(),
            ticket: ticket.clone(),
            seen: Rc::default(),
            owed: None,
            sent: 0,
            held: None,
            failed: false,
            done: false,
            latched: None,
            ends: 0,
            after_done: 0,
        })
    }
    fn expectations(
        &self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Expectations {
        let mut expect = self.0.expectations(header, media, ticket);
        if FLAW == MISCOUNTS_COPIES {
            expect.pages = header.page_count;
        }
        if FLAW == CLAIMS_LOADED_WIDTH {
            expect.loaded_width_mm = Some(TOY_WIDTH_MM);
        }
        expect
    }
}

fn rejected<const FLAW: u8>() -> Check {
    check_dialect(&fixture(broken::<FLAW>, ToyGate, Completion::Reported))
        .expect_err("a broken dialect passed")
        .check
}

#[test]
fn every_broken_dialect_is_rejected_by_its_check() {
    let got = [
        (rejected::<CHUNK_DEPENDENT>(), Check::DiP1),
        (rejected::<WHOLE_READS_ONLY>(), Check::DiP2),
        (rejected::<STUCK_ON_JUNK>(), Check::DiP3),
        (rejected::<OVERCONSUMES>(), Check::DiP3),
        (rejected::<BELIEVES_TRUNCATED>(), Check::DiP3),
        (rejected::<DISHONEST_BOUNDARY>(), Check::DiP4),
        (rejected::<ASKS_WHILE_PRINTING>(), Check::DiP5),
        (rejected::<ENDLESS_ROUND>(), Check::DiP5),
        (rejected::<NEVER_ASKS>(), Check::DiP5),
        (rejected::<HOLD_IS_CONTINUE>(), Check::Verdict),
        (rejected::<NO_COMPLETION>(), Check::Completion),
        (rejected::<DENIES_COMPLETION>(), Check::Completion),
        (rejected::<ANY_MODEL>(), Check::Model),
        (rejected::<REFUSES_OWN_MODEL>(), Check::Model),
        (rejected::<ACCEPTS_ANYTHING>(), Check::Refusal),
        (rejected::<MISCOUNTS_COPIES>(), Check::Gate),
        (rejected::<IGNORES_CHANGE>(), Check::Source),
        (rejected::<RESUMES_AFTER_ERROR>(), Check::DiP6),
        (rejected::<WRITES_AFTER_DONE>(), Check::DiP6),
        (rejected::<REFUSES_SAMPLE>(), Check::Fixture),
        (rejected::<FAILS_SOUND_JOB>(), Check::DiP1),
        (rejected::<NEVER_FINISHES>(), Check::DiP1),
        (rejected::<EMPTY_QUERY>(), Check::DiP5),
        (rejected::<OVERLONG_QUERY>(), Check::DiP5),
        (rejected::<PRINTS_CHANGED_PAGE>(), Check::Source),
        (rejected::<RESTARTS_AFTER_ERROR>(), Check::DiP6),
        (rejected::<STICKS_ON_OPEN_ONLY>(), Check::DiP6),
        (rejected::<RESUMES_PAST_DROPPED_ROW>(), Check::DiP6),
        (rejected::<PADS_SHORT_PAGES>(), Check::DiP7),
        (rejected::<DROPS_LEFTOVER_ROWS>(), Check::DiP7),
        (rejected::<ENDS_THE_PAGE_THEN_FAILS>(), Check::Source),
        (rejected::<FINISHES_THE_JOB_THEN_FAILS>(), Check::Source),
        (rejected::<CHANGES_ITS_ERROR>(), Check::DiP6),
        (rejected::<RESTARTS_AFTER_AN_OPEN_FAILURE>(), Check::DiP6),
        (rejected::<RESTARTS_IN_THE_FIRST_COPY>(), Check::DiP6),
        (rejected::<OVERLONG_BEFORE_FAILING>(), Check::Source),
        // Not wrong, but then no fault can come after a byte: refused.
        (rejected::<READS_THE_WHOLE_JOB_FIRST>(), Check::Fixture),
        (rejected::<STICKS_FOR_FOUR_CALLS>(), Check::DiP6),
        (rejected::<RESTARTS_IN_THE_SECOND_COPY>(), Check::DiP6),
        (rejected::<PADS_A_LOST_LAST_ROW>(), Check::DiP7),
        (rejected::<PADS_AN_EMPTY_PAGE>(), Check::DiP7),
        (rejected::<NEEDS_NO_BUSY_REPORT>(), Check::Completion),
        // One for each row the kit fails at, so none can be left out.
        (rejected::<RESTARTS_AFTER_A_FIRST_ROW_ERROR>(), Check::DiP6),
        (rejected::<RESTARTS_AFTER_A_MIDDLE_ROW_ERROR>(), Check::DiP6),
        (rejected::<RESTARTS_AFTER_A_LAST_ROW_ERROR>(), Check::DiP6),
        (rejected::<PADS_A_PAGE_CUT_AT_THE_MIDDLE>(), Check::DiP7),
        (
            rejected::<WRITES_ON_THE_FOURTH_CALL_AFTER_DONE>(),
            Check::DiP6,
        ),
    ];
    for (i, (got, want)) in got.into_iter().enumerate() {
        assert_eq!(got, want, "control {i}");
    }
}

// ── Broken gates and fixtures ──────────────────────────────────────────────

/// Accepts whatever it is shown.
struct Lenient;
struct Yes(u32, u64);
impl JobValidator for Yes {
    fn push(&mut self, _: &[u8]) -> Result<(), ValidationError> {
        Ok(())
    }
    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        Ok(JobSummary {
            pages: self.0,
            raster_lines: self.1,
            ..JobSummary::default()
        })
    }
    fn reset(&mut self) {}
}
impl ValidatorFactory for Lenient {
    type Validator = Yes;
    fn for_job(&self, e: &Expectations) -> Result<Yes, ValidationError> {
        Ok(Yes(e.pages, e.raster_lines.unwrap_or(0)))
    }
}

#[test]
fn a_gate_that_accepts_damage_is_rejected() {
    let got = check_dialect(&fixture(ToyDialect::default, Lenient, Completion::Reported));
    assert_eq!(got.unwrap_err().check, Check::Gate);
}

#[test]
fn a_fixture_that_gives_nothing_to_check_is_rejected() {
    let run = |edit: fn(&mut Fixture<ToyDialect, ToyGate>)| {
        let mut f = fixture(ToyDialect::default, ToyGate, Completion::Reported);
        edit(&mut f);
        check_dialect(&f).unwrap_err().check
    };
    assert_eq!(run(|f| f.pages.truncate(1)), Check::Fixture);
    assert_eq!(run(|f| f.pages = vec![page(40), page(1)]), Check::Fixture);
    assert_eq!(run(|f| f.replies.clear()), Check::Fixture);
    assert_eq!(
        run(|f| f.replies.retain(|r| r.1 != Verdict::Error)),
        Check::Fixture
    );
    assert_eq!(run(|f| f.command_ends = |_| None), Check::DiP4);
    // Another model's "reply" that is no reply at all.
    assert_eq!(run(|f| f.other_model.clear()), Check::Model);
    // The dialect wants a busy report first, and the printer sends none.
    assert_eq!(
        run(|f| f.replies.retain(|r| r.1 != Verdict::Busy)),
        Check::Completion
    );
    // Nothing to probe completion with, or something that is not one.
    assert_eq!(
        run(|f| f.completion_replies = CompletionReplies::Sends(Vec::new())),
        Check::Completion
    );
    assert_eq!(
        run(|f| f.completion_replies = CompletionReplies::PrinterHasNone),
        Check::Completion
    );
    assert_eq!(
        run(|f| f.completion_replies = CompletionReplies::Sends(vec![reply(event::IDLE, 0)])),
        Check::Completion
    );
    // A "completion reply" that is no reply at all.
    assert_eq!(
        run(|f| f.completion_replies = CompletionReplies::Sends(vec![Vec::new()])),
        Check::Completion
    );
    // A status model that reports, with no completion to show.
    assert_eq!(
        run(|f| f
            .replies
            .retain(|r| !matches!(r.1, Verdict::PageDone | Verdict::JobDone))),
        Check::Completion
    );
}

/// A status model that reports no completion, and samples that leave the
/// completion replies out: the kit sends them all the same.
#[test]
fn a_dialect_that_claims_completion_it_cannot_report_is_rejected() {
    let got = check_dialect(&fixture(
        broken::<CLAIMS_COMPLETION_UNREPORTED>,
        ToyGate,
        Completion::None,
    ));
    assert_eq!(got.expect_err("passed").check, Check::Completion);
}

/// A command may be cut in two as long as the chunk says `MidCommand`.
#[test]
fn a_split_command_that_is_labelled_passes() {
    let f = fixture(broken::<SPLITS_HONESTLY>, ToyGate, Completion::Reported);
    assert!(check_dialect(&f).is_ok());
}

/// A gate whose summary is not about the job it read.
struct Miscounting;
struct OnePageMore(<ToyGate as ValidatorFactory>::Validator);

impl JobValidator for OnePageMore {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        self.0.push(bytes)
    }
    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        self.0.finish().map(|s| JobSummary {
            pages: s.pages + 1,
            ..s
        })
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

impl ValidatorFactory for Miscounting {
    type Validator = OnePageMore;
    fn for_job(&self, expect: &Expectations) -> Result<OnePageMore, ValidationError> {
        ToyGate.for_job(expect).map(OnePageMore)
    }
}

#[test]
fn a_gate_that_miscounts_is_rejected() {
    let got = check_dialect(&fixture(
        ToyDialect::default,
        Miscounting,
        Completion::Reported,
    ));
    assert_eq!(got.unwrap_err().check, Check::Gate);
}

/// Only the device's own report says what is loaded. A dialect that fills the
/// width in from the chosen medium makes the gate claim a check nobody made.
#[test]
fn a_dialect_or_gate_that_claims_an_unmade_media_check_is_rejected() {
    let f = fixture(broken::<CLAIMS_LOADED_WIDTH>, ToyGate, Completion::Reported);
    assert_eq!(check_dialect(&f).expect_err("passed").check, Check::Gate);
    let f = fixture(ToyDialect::default, SaysChecked, Completion::Reported);
    assert_eq!(check_dialect(&f).expect_err("passed").check, Check::Gate);
}

struct SaysChecked;
struct Checked(<ToyGate as ValidatorFactory>::Validator);

impl JobValidator for Checked {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        self.0.push(bytes)
    }
    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        self.0.finish().map(|s| JobSummary {
            media_checked: true,
            ..s
        })
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

impl ValidatorFactory for SaysChecked {
    type Validator = Checked;
    fn for_job(&self, expect: &Expectations) -> Result<Checked, ValidationError> {
        ToyGate.for_job(expect).map(Checked)
    }
}

/// A gate that reads the job right and reports the wrong number of lines.
struct LineShort;
struct OneLineMore(<ToyGate as ValidatorFactory>::Validator);

impl JobValidator for OneLineMore {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        self.0.push(bytes)
    }
    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        self.0.finish().map(|s| JobSummary {
            raster_lines: s.raster_lines + 1,
            ..s
        })
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

impl ValidatorFactory for LineShort {
    type Validator = OneLineMore;
    fn for_job(&self, expect: &Expectations) -> Result<OneLineMore, ValidationError> {
        ToyGate.for_job(expect).map(OneLineMore)
    }
}

#[test]
fn a_gate_that_miscounts_lines_is_rejected() {
    let got = check_dialect(&fixture(
        ToyDialect::default,
        LineShort,
        Completion::Reported,
    ));
    assert_eq!(got.unwrap_err().check, Check::Gate);
}

/// Under a model that reports no completion, "done" in one phase only is still
/// "done"; and leaving the probes out is not a way round the check.
#[test]
fn done_without_reported_completion_is_found_in_any_phase() {
    let f = fixture(
        broken::<DONE_ONLY_WHILE_AWAITING>,
        ToyGate,
        Completion::None,
    );
    assert_eq!(
        check_dialect(&f).expect_err("passed").check,
        Check::Completion
    );
    let mut f = fixture(
        broken::<CLAIMS_COMPLETION_UNREPORTED>,
        ToyGate,
        Completion::None,
    );
    f.completion_replies = CompletionReplies::Sends(Vec::new());
    assert_eq!(
        check_dialect(&f).expect_err("passed").check,
        Check::Completion
    );
}

/// A dialect that says what is loaded is refused even where the gate takes no
/// notice of it.
#[test]
fn a_claimed_loaded_width_is_refused_whatever_the_gate_does() {
    let f = fixture(
        broken::<CLAIMS_LOADED_WIDTH>,
        NeverChecks,
        Completion::Reported,
    );
    assert_eq!(check_dialect(&f).expect_err("passed").check, Check::Gate);
}

struct NeverChecks;
struct Unchecked(<ToyGate as ValidatorFactory>::Validator);

impl JobValidator for Unchecked {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        self.0.push(bytes)
    }
    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        self.0.finish().map(|s| JobSummary {
            media_checked: false,
            ..s
        })
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

impl ValidatorFactory for NeverChecks {
    type Validator = Unchecked;
    fn for_job(&self, expect: &Expectations) -> Result<Unchecked, ValidationError> {
        ToyGate.for_job(expect).map(Unchecked)
    }
}

/// Saying outright that there is no completion reply is allowed where none is
/// reported.
#[test]
fn a_printer_with_no_completion_reply_may_say_so() {
    let mut f = fixture(unreported, ToyGate, Completion::None);
    f.completion_replies = CompletionReplies::PrinterHasNone;
    assert!(check_dialect(&f).is_ok());
}

/// An ordinary reply read as "done", in one phase, under a model that reports
/// no completion: the completion probes all mean what they should.
#[test]
fn an_ordinary_reply_read_as_done_is_rejected() {
    let page = check_dialect(&fixture(
        broken::<IDLE_IS_PAGE_DONE_WHILE_AWAITING>,
        ToyGate,
        Completion::None,
    ));
    assert_eq!(page.expect_err("passed").check, Check::Completion);
    let job = check_dialect(&fixture(
        broken::<IDLE_IS_JOB_DONE_WHILE_AWAITING>,
        ToyGate,
        Completion::None,
    ));
    assert_eq!(job.expect_err("passed").check, Check::Completion);
}
