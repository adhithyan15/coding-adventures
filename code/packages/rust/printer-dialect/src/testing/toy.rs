//! `ToyDialect`: a tiny printer language that exists only to be specified
//! completely (PRN03, "The toy language"). It drives every branch of the
//! session engine and gives the conformance kit a second, unrelated language,
//! so that nothing in either is shaped around one printer family.
//!
//! ## Host to printer
//!
//! Every command is `A5 op len_lo len_hi payload[len]`:
//!
//! | op  | name  | payload |
//! |-----|-------|---------|
//! | `Q` | query | none; only outside a job |
//! | `J` | job   | pages (`u32` LE, at least 1) |
//! | `P` | page  | width (`u16` LE), height (`u16` LE), in dots |
//! | `R` | row   | exactly `ceil(width / 8)` bytes, bit 7 first |
//! | `E` | end   | one byte: 1 on the last page of the job, else 0 |
//!
//! ```text
//!   J pages | { P w h | R x h | E last } x pages
//! ```
//!
//! ## Printer to host
//!
//! Eight bytes: `5A model event errors width_mm 00 00 check`, where `check` is
//! the XOR of the first seven. A frame whose check is wrong costs one byte.
//!
//! | event | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 |
//! |---|---|---|---|---|---|---|---|---|---|---|
//! | verdict | continue | busy | idle | page done | ready | job done | hold | error | extend | lost |
//!
//! Under a status model that does not report completion, events 3 and 5 mean
//! `continue`.
//!
//! `errors` bits: 0 cover open, 1 media out, 2 media jam, 3 cooling (a
//! warning, not an error). Any of bits 0..2 turns every event except `hold`
//! and `lost` into an error.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use command_stream::validate::{JobSummary, JobValidator, RuleId, ValidationError};
use print_media::{standard::continuous_roll, Hmm, Media, Orientation, ResolvedMedia, Sides};
use print_raster::{PixelLayout, RasterSpec, Resolution, RowSource};
use printer_model::{
    ColorMode, Completion, CutSupport, DeviceIdentity, DeviceJob, DeviceState, FeatureSet,
    InputForm, JobSourceError, JobTicket, MediaSupport, PageData, PageFlow, PrinterCapabilities,
    PrinterStatus, Quality, RasterAccept, Reason, ReasonKind, Severity, StatusModel, VendorStatus,
};

use crate::{
    Boundary, DialectError, Emit, EncodeError, Expectations, FrameError, Framed, JobEncoder,
    JobHeader, JobPhase, ModelMatch, Report, StreamDialect, ValidatorFactory, Verdict, MIN_CHUNK,
};

/// The model code this dialect drives.
pub const TOY_MODEL: u8 = 0x54;
/// The toy printer's only tape.
pub const TOY_WIDTH_MM: u8 = 40;
pub const TOY_WIDTH_PX: u32 = 320;
pub const TOY_MAX_LINES: u32 = 10_000;
pub const TOY_DPI: u16 = 203;
pub const TOY_REPLY_BYTES: usize = 8;
const MARK: u8 = 0xA5;

/// The events of a reply, by code.
pub mod event {
    pub const CONTINUE: u8 = 0;
    pub const BUSY: u8 = 1;
    pub const IDLE: u8 = 2;
    pub const PAGE_DONE: u8 = 3;
    pub const READY: u8 = 4;
    pub const JOB_DONE: u8 = 5;
    pub const HOLD: u8 = 6;
    pub const ERROR: u8 = 7;
    pub const EXTEND: u8 = 8;
    pub const LOST: u8 = 9;
}

pub const COVER_OPEN: u8 = 1;
pub const MEDIA_OUT: u8 = 2;
pub const MEDIA_JAM: u8 = 4;
pub const COOLING: u8 = 8;

/// Builds a reply as the toy printer sends it.
pub fn toy_reply(model: u8, event: u8, errors: u8, width_mm: u8) -> [u8; TOY_REPLY_BYTES] {
    let mut r = [0x5A, model, event, errors, width_mm, 0, 0, 0];
    r[7] = r[..7].iter().fold(0, |a, b| a ^ b);
    r
}

/// The status request.
pub const TOY_QUERY: [u8; 4] = [MARK, b'Q', 0, 0];

/// One command read from the front of a stream.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ToyCommand<'a> {
    pub op: u8,
    pub payload: &'a [u8],
    /// Bytes the whole command took.
    pub len: usize,
}

/// A byte where a command should start was not the mark.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BadMark;

/// The first command of `bytes`. `Ok(None)` means more bytes are needed.
pub fn toy_command(bytes: &[u8]) -> Result<Option<ToyCommand<'_>>, BadMark> {
    if bytes.first().is_some_and(|&b| b != MARK) {
        return Err(BadMark);
    }
    let Some(head) = bytes.get(..4) else {
        return Ok(None);
    };
    let len = usize::from(u16::from_le_bytes([head[2], head[3]]));
    Ok(bytes.get(4..4 + len).map(|payload| ToyCommand {
        op: head[1],
        payload,
        len: 4 + len,
    }))
}

/// Where each command of a job ends. The decoder the conformance kit uses to
/// check that boundaries are honest (DI-P4).
pub fn toy_command_ends(mut bytes: &[u8]) -> Option<Vec<usize>> {
    let mut ends = Vec::new();
    let mut at = 0;
    while !bytes.is_empty() {
        let len = toy_command(bytes).ok()??.len;
        at += len;
        ends.push(at);
        bytes = &bytes[len..];
    }
    Some(ends)
}

/// The dialect. Its [`StatusModel`] is a parameter, so that a session can be
/// driven through every combination.
#[derive(Clone, Debug)]
pub struct ToyDialect {
    pub model: StatusModel,
    asked: bool,
}

impl ToyDialect {
    /// Reported completion, one page at a time, queried only when idle.
    pub const REPORTED: StatusModel = StatusModel {
        unsolicited: true,
        poll_idle: true,
        poll_busy: false,
        completion: Completion::Reported,
        page_flow: PageFlow::AwaitEachPage,
    };

    pub fn new(model: StatusModel) -> Self {
        ToyDialect {
            model,
            asked: false,
        }
    }

    /// The tape this printer takes.
    pub fn media() -> Media {
        let dots = |n: u32| Hmm(n * Hmm::PER_INCH / u32::from(TOY_DPI));
        continuous_roll(
            Hmm(u32::from(TOY_WIDTH_MM) * 100),
            dots(1),
            dots(TOY_MAX_LINES),
        )
    }

    fn resolved() -> ResolvedMedia {
        ResolvedMedia {
            media: Self::media(),
            dpi_x: TOY_DPI,
            dpi_y: TOY_DPI,
            printable_width_px: TOY_WIDTH_PX,
            printable_height_px: None,
            min_length_px: 1,
            max_length_px: TOY_MAX_LINES,
            offset_x_px: 0,
            offset_y_px: 0,
        }
    }
}

impl Default for ToyDialect {
    fn default() -> Self {
        ToyDialect::new(Self::REPORTED)
    }
}

impl StreamDialect for ToyDialect {
    type Frame = [u8; TOY_REPLY_BYTES];
    type Encoder = ToyEncoder;

    fn name(&self) -> &'static str {
        "toy"
    }

    fn completion_needs_busy(&self) -> bool {
        self.model.completion == Completion::Reported
    }

    fn capabilities(&self, id: &DeviceIdentity) -> PrinterCapabilities {
        PrinterCapabilities {
            inputs: vec![InputForm::Raster(RasterAccept {
                layouts: vec![PixelLayout::Mono1],
                resolutions: vec![Resolution {
                    x_dpi: TOY_DPI,
                    y_dpi: TOY_DPI,
                }],
                max_width_px: TOY_WIDTH_PX,
                max_length_px: Some(TOY_MAX_LINES),
            })],
            media: MediaSupport {
                supported: vec![Self::media()],
                loaded: None,
                custom: None,
                resolved: vec![Self::resolved()],
            },
            features: FeatureSet {
                cut: CutSupport::None,
                duplex: false,
                native_copies: 1,
                colors: vec![ColorMode::Monochrome],
                qualities: vec![Quality::Standard],
                cancel_while_printing: false,
            },
            status_model: self.status_model(id),
        }
    }

    fn status_model(&self, _id: &DeviceIdentity) -> StatusModel {
        self.model
    }

    fn connect_bytes(&self, _id: &DeviceIdentity) -> &[u8] {
        &[]
    }

    fn status_request(
        &mut self,
        _id: &DeviceIdentity,
        phase: JobPhase,
        out: &mut [u8],
    ) -> Option<usize> {
        let allowed = match phase {
            JobPhase::Idle | JobPhase::Preflight => self.model.poll_idle,
            JobPhase::Sending { .. } | JobPhase::Awaiting { .. } => self.model.poll_busy,
        };
        if self.asked || !(allowed || flawed!(asks_in_any_phase)) {
            return None;
        }
        out.get_mut(..TOY_QUERY.len())?.copy_from_slice(&TOY_QUERY);
        self.asked = true;
        Some(TOY_QUERY.len())
    }

    fn reset_framing(&mut self) {
        self.asked = false;
    }

    fn frame_status(&mut self, bytes: &[u8]) -> Framed<Self::Frame> {
        let bad = Framed {
            consumed: 1,
            frame: Some(Err(FrameError::Unrecognised)),
        };
        if bytes.first().is_some_and(|&b| b != 0x5A) {
            if flawed!(garbage_consumes_nothing) {
                return Framed { consumed: 0, ..bad };
            }
            return bad;
        }
        let Some(head) = bytes.get(..TOY_REPLY_BYTES) else {
            if flawed!(whole_frame_per_read) && !bytes.is_empty() {
                return bad;
            }
            return Framed {
                consumed: 0,
                frame: None,
            };
        };
        if head.iter().fold(0, |a, b| a ^ b) != 0 {
            return bad;
        }
        let mut frame = [0; TOY_REPLY_BYTES];
        frame.copy_from_slice(head);
        Framed {
            consumed: TOY_REPLY_BYTES,
            frame: Some(Ok(frame)),
        }
    }

    fn interpret(&mut self, frame: &Self::Frame, _phase: JobPhase) -> Report {
        let [_, model, code, errors, width, ..] = *frame;
        let mut status = PrinterStatus::default();
        let reasons = [
            (COVER_OPEN, ReasonKind::CoverOpen, Severity::Error),
            (MEDIA_OUT, ReasonKind::MediaEmpty, Severity::Error),
            (MEDIA_JAM, ReasonKind::MediaJam, Severity::Error),
            (COOLING, ReasonKind::Cooling, Severity::Warning),
        ];
        for (bit, kind, severity) in reasons {
            if errors & bit != 0 {
                status.reasons.insert(Reason { kind, severity });
            }
        }
        // A bit this dialect does not know is an error, never ignored.
        let unknown = errors & !(COVER_OPEN | MEDIA_OUT | MEDIA_JAM | COOLING) != 0
            && !flawed!(unknown_errors_ignored);
        if (code == event::ERROR && !status.has_error()) || unknown {
            status.reasons.insert(Reason {
                kind: ReasonKind::Other,
                severity: Severity::Error,
            });
        }
        status.state = if status.has_error() {
            DeviceState::Stopped
        } else if code == event::BUSY {
            DeviceState::Processing
        } else {
            DeviceState::Idle
        };
        status.loaded_media = (width == TOY_WIDTH_MM).then(Self::media);
        status.vendor = VendorStatus::new("toy", frame);
        // Contract 6: only a model that reports completion ever says "done".
        let reported = self.model.completion == Completion::Reported;
        let verdict = match code {
            event::HOLD => Verdict::Hold,
            event::LOST => Verdict::Lost,
            _ if status.has_error() => Verdict::Error,
            event::BUSY => Verdict::Busy,
            event::IDLE => Verdict::Idle,
            event::PAGE_DONE if reported => Verdict::PageDone,
            event::READY => Verdict::ReadyForNext,
            event::JOB_DONE if reported => Verdict::JobDone,
            event::EXTEND => Verdict::Extend,
            _ => Verdict::Continue,
        };
        let model = if model == TOY_MODEL {
            ModelMatch::Expected
        } else {
            ModelMatch::Other
        };
        Report {
            status,
            verdict,
            model,
        }
    }

    fn begin_job(
        &mut self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Result<ToyEncoder, DialectError> {
        if ticket.copies == 0 || ticket.copies > printer_model::MAX_COPIES {
            return Err(DialectError::BadCopies);
        }
        let plain = ticket.orientation == Orientation::Portrait
            && ticket.sides == Sides::One
            && matches!(ticket.color, ColorMode::Auto | ColorMode::Monochrome)
            && ticket.vendor.iter().next().is_none()
            && !ticket.finishing.staple
            && !ticket.finishing.punch;
        if !plain {
            return Err(DialectError::UnsupportedOption);
        }
        if *media != Self::resolved() {
            return Err(DialectError::UnsupportedMedia);
        }
        if header.page_count == 0 {
            return Err(DialectError::EmptyPage);
        }
        if header.page_specs.len() != header.page_count as usize {
            return Err(DialectError::UnsupportedInput);
        }
        for (page, spec) in (0..).zip(header.page_specs) {
            if spec.layout != PixelLayout::Mono1 {
                return Err(DialectError::UnsupportedInput);
            }
            if (spec.resolution.x_dpi, spec.resolution.y_dpi) != (TOY_DPI, TOY_DPI) {
                return Err(DialectError::WrongResolution { page });
            }
            if spec.width == 0 || spec.height == 0 {
                return Err(DialectError::EmptyPage);
            }
            if spec.width > TOY_WIDTH_PX {
                return Err(DialectError::TooWide {
                    page,
                    max: TOY_WIDTH_PX,
                });
            }
            if spec.height > TOY_MAX_LINES {
                return Err(DialectError::TooLong {
                    page,
                    max: TOY_MAX_LINES,
                });
            }
        }
        Ok(ToyEncoder {
            pages: header.page_specs.to_vec(),
            copies: ticket.copies,
            stage: Stage::Job,
            page: 0,
            copy: 0,
            line: 0,
            source: None,
            failed: None,
        })
    }

    fn expectations(
        &self,
        header: &JobHeader<'_>,
        _media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Expectations {
        let lines: u64 = header.page_specs.iter().map(|s| u64::from(s.height)).sum();
        Expectations {
            pages: header.page_count.saturating_mul(u32::from(ticket.copies)),
            raster_lines: Some(lines.saturating_mul(u64::from(ticket.copies))),
            // The engine's to fill in, from the device's report.
            loaded_width_mm: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Job,
    Page,
    Rows,
    End,
    Done,
}

/// The encoder of one accepted toy job. Writes whole commands only.
pub struct ToyEncoder {
    pages: Vec<RasterSpec>,
    copies: u16,
    stage: Stage,
    page: usize,
    copy: u16,
    line: u32,
    source: Option<Box<dyn RowSource>>,
    /// DI-P6: the first failure, repeated for ever after. A call that failed
    /// half way has already moved past rows nobody received.
    failed: Option<EncodeError>,
}

fn put(out: &mut [u8], at: &mut usize, op: u8, payload: &[u8]) {
    let n = payload.len();
    out[*at..*at + 4].copy_from_slice(&[MARK, op, n as u8, (n >> 8) as u8]);
    out[*at + 4..*at + 4 + n].copy_from_slice(payload);
    *at += 4 + n;
}

impl JobEncoder for ToyEncoder {
    fn next(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        // A caller's mistake: nothing has moved, so it does not stick.
        if out.len() < MIN_CHUNK {
            return Err(EncodeError::BufferTooSmall);
        }
        if let Some(error) = self.failed {
            return Err(error);
        }
        // Marked failed before the source is called and cleared after, so
        // that a panic out of it, caught by the caller, leaves the mark: the
        // encoder has moved past rows nobody received.
        self.failed = Some(EncodeError::Source(JobSourceError::Unavailable));
        let result = self.write(job, out);
        self.failed = result.err().filter(|_| !flawed!(failure_forgotten));
        result
    }
}

impl ToyEncoder {
    fn write(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        let mut len = 0;
        let mut boundary = Boundary::Command;
        if flawed!(row_restarts_per_call) {
            self.line = 0;
        }
        // The largest command is a row of 40 bytes plus 4.
        while out.len() - len >= 64 {
            match self.stage {
                Stage::Job => {
                    let total = (self.pages.len() as u32).saturating_mul(u32::from(self.copies));
                    put(out, &mut len, b'J', &total.to_le_bytes());
                    self.stage = Stage::Page;
                }
                Stage::Page => {
                    let spec = self.pages[self.page];
                    let PageData::Rows(source) = job
                        .open_page(self.page as u32)
                        .map_err(EncodeError::Source)?
                    else {
                        return Err(EncodeError::SpecChanged);
                    };
                    if source.spec() != spec {
                        return Err(EncodeError::SpecChanged);
                    }
                    self.source = Some(source);
                    let w = (spec.width as u16).to_le_bytes();
                    let h = (spec.height as u16).to_le_bytes();
                    put(out, &mut len, b'P', &[w[0], w[1], h[0], h[1]]);
                    self.line = 0;
                    self.stage = Stage::Rows;
                }
                Stage::Rows => {
                    let spec = self.pages[self.page];
                    let bytes = spec.row_bytes().map_err(|_| EncodeError::SpecChanged)?;
                    let mut row = vec![0; bytes];
                    let source = self.source.as_mut().ok_or(EncodeError::SpecChanged)?;
                    if !matches!(source.next_row(&mut row), Ok(true)) {
                        return Err(EncodeError::Source(JobSourceError::Unavailable));
                    }
                    put(out, &mut len, b'R', &row);
                    self.line += 1;
                    if self.line >= spec.height {
                        // A source with rows left over is not the page that
                        // was accepted: printing it would cut it short.
                        if !matches!(source.next_row(&mut row), Ok(false))
                            && !flawed!(leftover_rows_ignored)
                        {
                            return Err(EncodeError::SpecChanged);
                        }
                        self.stage = Stage::End;
                    }
                }
                Stage::End => {
                    let last = self.page + 1 == self.pages.len() && self.copy + 1 == self.copies;
                    put(out, &mut len, b'E', &[u8::from(last)]);
                    if !flawed!(page_end_marked_command) {
                        boundary = Boundary::PageEnd {
                            page: self.page as u32,
                            copy: self.copy,
                        };
                    }
                    self.source = None;
                    self.page += 1;
                    if self.page == self.pages.len() {
                        self.page = 0;
                        self.copy += 1;
                    }
                    self.stage = if last { Stage::Done } else { Stage::Page };
                    break;
                }
                Stage::Done => break,
            }
        }
        if len == 0 {
            Ok(Emit::Done)
        } else {
            Ok(Emit::Bytes { len, boundary })
        }
    }
}

/// Where the validator is in the job's grammar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expect {
    Job,
    Page,
    Row { left: u16, bytes: usize },
    End,
    Nothing,
}

/// The second opinion, written from the table in the module documentation and
/// sharing nothing with the encoder but the command reader.
#[derive(Debug)]
pub struct ToyValidator {
    expect: Expectations,
    state: Expect,
    declared: u32,
    pages: u32,
    lines: u64,
    bytes: u64,
    index: u32,
    held: Vec<u8>,
    failed: Option<ValidationError>,
}

impl ToyValidator {
    pub fn new(expect: Expectations) -> Self {
        ToyValidator {
            expect,
            state: Expect::Job,
            declared: 0,
            pages: 0,
            lines: 0,
            bytes: 0,
            index: 0,
            held: Vec::new(),
            failed: None,
        }
    }

    fn error(&self, rule: &'static str) -> ValidationError {
        ValidationError {
            at: self.bytes,
            command_index: self.index,
            rule: RuleId(rule),
            cause: None,
        }
    }

    fn command(&mut self, op: u8, payload: &[u8]) -> Result<(), ValidationError> {
        match (self.state, op, payload) {
            (Expect::Job, b'J', &[a, b, c, d]) => {
                self.declared = u32::from_le_bytes([a, b, c, d]);
                if self.declared == 0 || self.declared != self.expect.pages {
                    return Err(self.error("TOY-COUNT"));
                }
                self.state = Expect::Page;
            }
            (Expect::Page, b'P', &[a, b, c, d]) => {
                let width = u16::from_le_bytes([a, b]);
                let left = u16::from_le_bytes([c, d]);
                if width == 0 || u32::from(width) > TOY_WIDTH_PX || left == 0 {
                    return Err(self.error("TOY-SHAPE"));
                }
                if self
                    .expect
                    .loaded_width_mm
                    .is_some_and(|w| w != TOY_WIDTH_MM)
                {
                    return Err(self.error("TOY-MEDIA"));
                }
                self.state = Expect::Row {
                    left,
                    bytes: usize::from(width).div_ceil(8),
                };
            }
            (Expect::Row { left, bytes }, b'R', row) if row.len() == bytes => {
                self.lines += 1;
                self.state = if left == 1 {
                    Expect::End
                } else {
                    Expect::Row {
                        left: left - 1,
                        bytes,
                    }
                };
            }
            (Expect::End, b'E', &[last]) => {
                self.pages += 1;
                let done = self.pages == self.declared;
                if last != u8::from(done) {
                    return Err(self.error("TOY-LAST"));
                }
                self.state = if done { Expect::Nothing } else { Expect::Page };
            }
            _ => return Err(self.error("TOY-ORDER")),
        }
        self.index += 1;
        Ok(())
    }
}

impl JobValidator for ToyValidator {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        // Held bytes are at most one command: 4 plus a `u16` of payload.
        for &b in bytes {
            self.held.push(b);
            self.bytes += 1;
            let result = match toy_command(&self.held) {
                Ok(None) => continue,
                Ok(Some(ToyCommand { op, payload, .. })) => {
                    let payload = payload.to_vec();
                    self.command(op, &payload)
                }
                Err(BadMark) => Err(self.error("TOY-MARK")),
            };
            self.held.clear();
            if let Err(e) = result {
                self.failed = Some(e);
                return Err(e);
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        let rule = if self.state != Expect::Nothing || !self.held.is_empty() {
            Some("TOY-TRUNCATED")
        } else if self.expect.raster_lines.is_some_and(|n| n != self.lines)
            && !flawed!(expected_lines_ignored)
        {
            Some("TOY-LINES")
        } else {
            None
        };
        if let Some(rule) = rule {
            let e = self.error(rule);
            self.failed = Some(e);
            return Err(e);
        }
        let summary = JobSummary {
            pages: self.pages,
            raster_lines: self.lines,
            bytes: self.bytes,
            media_checked: self.expect.loaded_width_mm.is_some(),
        };
        // Done until reset.
        self.failed = Some(self.error("TOY-FINISHED"));
        Ok(summary)
    }

    fn reset(&mut self) {
        *self = ToyValidator::new(self.expect);
    }
}

/// The toy dialect's [`ValidatorFactory`].
#[derive(Clone, Copy, Debug, Default)]
pub struct ToyGate;

impl ValidatorFactory for ToyGate {
    type Validator = ToyValidator;

    fn for_job(&self, expect: &Expectations) -> Result<ToyValidator, ValidationError> {
        Ok(ToyValidator::new(*expect))
    }
}
