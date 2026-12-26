//! The printer's half: bytes in, events and pages out (PRN04 `QlDecoder`).
//!
//! The validator asks "is this one well-formed job?". The decoder asks what a
//! printer would do with a stream that may hold many jobs, status requests
//! between them, and an abandoned half job cleared by `00 ... 1B 40`.
//!
//! ```text
//!   idle --1B 69 61 01--> raster mode --print info--> page open
//!   page open --line, line, ...--> --0C | 1A--> a Page event, page closed
//!   1B 40 at any command boundary: back to idle, the open page is dropped
//! ```
//!
//! ## Hostile input
//!
//! It fails closed. Anything unknown, unsupported, oversized or out of place is
//! a typed [`DecodeError`], and a decoder that has failed stays failed until
//! [`QlDecoder::reset`]. What was decoded before the fault is returned with it
//! ([`PushError`]), so any chunking of a stream tells the same story. Between
//! calls it holds one partial command and at most one page, whose size the
//! injected [`ModelLimits`] bounds; a call returns events in proportion to its
//! input.

use alloc::vec::Vec;

use command_stream::record::uint_at;
use command_stream::stream::{Event, Limits, Mode, Node, StreamParser};
use command_stream::validate::RuleId;
use command_stream::{Error, ErrorKind};

use crate::flaw::{Flaw, Flaws};
use crate::model::{inside_print_area, ModelLimits, Tape};
use crate::table::*;
use crate::validator;

/// Why the stream was refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DecodeErrorKind {
    UnknownCommand,
    /// A command of the language that this model does not take.
    UnsupportedCommand,
    BadParameter,
    BadLineLength,
    MissingPrintInfo,
    /// The lines of a page are not as many as it declared.
    LineCountMismatch,
    InkOutsidePrintArea,
    TooManyLines,
    NotRasterMode,
    /// A command that may not come while a page is open, or after its first line.
    OutOfOrder,
    /// The stream ended inside a command or a page.
    Truncated,
    /// A declared length beyond what any command may have.
    TooLarge,
    /// The injected [`ModelLimits`] contradict themselves.
    BadModel,
}

/// A refusal: where, and why. It never holds input bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DecodeError {
    /// Byte offset since the decoder was made, reset or last finished.
    pub at: u64,
    pub kind: DecodeErrorKind,
}

impl DecodeError {
    /// The validator rule that speaks of the same fault.
    pub fn rule(&self) -> RuleId {
        use DecodeErrorKind as K;
        match self.kind {
            K::UnknownCommand => validator::V11,
            K::UnsupportedCommand => validator::V10,
            K::LineCountMismatch => validator::V2,
            K::BadLineLength | K::InkOutsidePrintArea => validator::V3,
            K::TooManyLines => validator::V4,
            K::MissingPrintInfo | K::NotRasterMode | K::OutOfOrder => validator::ORDER_RULE,
            K::BadModel => validator::MODEL_RULE,
            K::BadParameter | K::Truncated | K::TooLarge => RuleId::PARSE,
        }
    }
}

impl From<Error> for DecodeError {
    fn from(e: Error) -> Self {
        use DecodeErrorKind as K;
        let kind = match e.kind {
            ErrorKind::UnknownCommand => K::UnknownCommand,
            ErrorKind::Truncated => K::Truncated,
            ErrorKind::LengthTooLarge { .. } | ErrorKind::TooLong | ErrorKind::TooManyNodes => {
                K::TooLarge
            }
            _ => K::BadParameter,
        };
        DecodeError { at: e.at, kind }
    }
}

/// A push that failed: what was decoded before the fault, and the fault. The
/// events are kept so that the outcome does not depend on how the stream was
/// cut into chunks.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PushError {
    pub events: Vec<DecodedEvent>,
    pub error: DecodeError,
}

/// One printed page, its lines as the head received them.
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct DecodedPage {
    /// All lines end to end, `line_bytes` each, stream bit 0 first.
    pub lines: Vec<u8>,
    pub line_bytes: u8,
    /// The tape the page was declared for.
    pub tape: Tape,
    /// Auto cut was on.
    pub cut: bool,
    pub high_quality: bool,
    pub first_page: bool,
    /// Ended with `1A`.
    pub last_page: bool,
    flaws: Flaws,
}

impl DecodedPage {
    /// The number of raster lines.
    pub fn height(&self) -> usize {
        self.lines
            .len()
            .checked_div(usize::from(self.line_bytes))
            .unwrap_or(0)
    }

    /// The width of the page as a reader sees it, in dots.
    pub fn width(&self) -> usize {
        usize::from(self.tape.print_pins)
    }

    /// Is the dot at column `x` (0 = left, as read), row `y` black?
    ///
    /// The head's first byte is at the right-hand margin, so the line is
    /// mirrored: `stream bit = right_pins + (print_pins - 1 - x)`.
    pub fn dot(&self, x: usize, y: usize) -> bool {
        let Some(mirrored) = self.width().checked_sub(1).and_then(|w| w.checked_sub(x)) else {
            return false;
        };
        let column = self.flaws.pick(Flaw::Unmirrored, x, mirrored);
        let bit = usize::from(self.tape.right_pins).saturating_add(column);
        y.checked_mul(usize::from(self.line_bytes))
            .and_then(|start| start.checked_add(bit / 8))
            .and_then(|at| self.lines.get(at))
            .is_some_and(|byte| byte & (0x80u8 >> (bit % 8)) != 0)
    }

    /// The page as packed one-bit rows: `width().div_ceil(8)` bytes a row, the
    /// leftmost dot in the most significant bit, 1 = black.
    pub fn to_mono1(&self) -> Vec<u8> {
        let width = self.width();
        let mut out = Vec::new();
        for y in 0..self.height() {
            for left in (0..width).step_by(8) {
                // `dot` is false past the right edge, so a short last byte is
                // padded with white.
                out.push((0usize..8).fold(0u8, |byte, bit| {
                    let black = self.dot(left.saturating_add(bit), y);
                    byte | (u8::from(black) << (7usize.saturating_sub(bit)))
                }));
            }
        }
        out
    }
}

/// Something the printer did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DecodedEvent {
    Initialized,
    StatusRequested,
    /// One raster line was taken into the open page.
    Line,
    Page(DecodedPage),
}

struct OpenPage {
    tape: Tape,
    declared: u64,
    count: u32,
    high_quality: bool,
    first_page: bool,
    lines: Vec<u8>,
}

/// What the printer remembers between commands.
struct Printer {
    model: ModelLimits,
    raster: bool,
    cut: bool,
    page: Option<OpenPage>,
    flaws: Flaws,
}

impl Printer {
    fn clear(&mut self) {
        self.raster = false;
        self.cut = false;
        self.page = None;
    }

    fn apply(&mut self, node: &Node<'_>, out: &mut Vec<DecodedEvent>) -> Result<(), DecodeError> {
        use DecodeErrorKind as K;
        let fail = |kind| {
            Err(DecodeError {
                at: node.offset,
                kind,
            })
        };
        let value = |i| uint_at(&node.values, i).unwrap_or(0);
        let model = self.model;
        // Settings and print information need raster mode and come before a
        // page's first line.
        let setting = matches!(
            node.id,
            PRINT_INFO | VARIOUS_MODE | CUT_EVERY | EXPANDED_MODE | MARGIN
        );
        if setting {
            if !self.raster {
                return fail(K::NotRasterMode);
            }
            if self.page.as_ref().is_some_and(|p| p.count > 0) {
                return fail(K::OutOfOrder);
            }
        }
        match node.id {
            INVALIDATE => {}
            INITIALIZE => {
                self.clear();
                out.push(DecodedEvent::Initialized);
            }
            STATUS_REQUEST => {
                if self.page.is_some() {
                    return fail(K::OutOfOrder);
                }
                out.push(DecodedEvent::StatusRequested);
            }
            SWITCH_MODE => {
                if self.page.is_some() {
                    return fail(K::OutOfOrder);
                }
                self.raster = true;
            }
            PRINT_INFO => {
                let width = u8::try_from(value(2)).unwrap_or(0);
                let (true, 0, Some(tape)) =
                    (matches!(value(1), 0x0A | 0x4A), value(3), model.tape(width))
                else {
                    return fail(K::BadParameter);
                };
                let declared = value(4);
                if declared > u64::from(model.max_lines) {
                    return fail(K::TooManyLines);
                }
                if declared < u64::from(model.min_lines) {
                    return fail(K::BadParameter);
                }
                self.page = Some(OpenPage {
                    tape,
                    declared,
                    count: 0,
                    high_quality: value(0) & 0x40 != 0,
                    first_page: value(5) == 0,
                    lines: Vec::new(),
                });
            }
            VARIOUS_MODE => self.cut = value(0) & 0x40 != 0,
            CUT_EVERY | EXPANDED_MODE => {}
            MARGIN => {
                if !(u64::from(model.min_margin)..=u64::from(model.max_margin)).contains(&value(0))
                {
                    return fail(K::BadParameter);
                }
            }
            RASTER_LINE => {
                if !self.raster {
                    return fail(K::NotRasterMode);
                }
                let flaws = self.flaws;
                let Some(page) = self.page.as_mut() else {
                    return fail(K::MissingPrintInfo);
                };
                if node.payload.len() != usize::from(model.line_bytes) {
                    return fail(K::BadLineLength);
                }
                if !inside_print_area(node.payload, page.tape) {
                    return fail(K::InkOutsidePrintArea);
                }
                // Checked before the line is stored.
                let room = flaws.pick(Flaw::UnboundedPage, u64::MAX, page.declared);
                if u64::from(page.count) >= room {
                    return fail(K::LineCountMismatch);
                }
                page.count = page.count.saturating_add(1);
                page.lines.extend_from_slice(node.payload);
                out.push(DecodedEvent::Line);
            }
            PRINT | PRINT_FEED => {
                let Some(page) = self.page.take() else {
                    return fail(K::MissingPrintInfo);
                };
                if u64::from(page.count) != page.declared {
                    return fail(K::LineCountMismatch);
                }
                out.push(DecodedEvent::Page(DecodedPage {
                    lines: page.lines,
                    line_bytes: model.line_bytes,
                    tape: page.tape,
                    cut: self.cut,
                    high_quality: page.high_quality,
                    first_page: page.first_page,
                    last_page: node.id == PRINT_FEED,
                    flaws: self.flaws,
                }));
            }
            _ => return fail(K::UnsupportedCommand),
        }
        Ok(())
    }
}

/// A printer lives longer than any job, so the stream totals are unbounded;
/// every bound on what is *held* stays.
const STREAM_LIMITS: Limits = Limits {
    max_nodes: u64::MAX,
    max_total_bytes: u64::MAX,
    ..LIMITS
};

/// An incremental decoder for one printer of a given model.
pub struct QlDecoder {
    parser: StreamParser,
    printer: Printer,
    /// Bytes of this stream so far, to say where a cut-off one ended.
    seen: u64,
    failure: Option<DecodeError>,
}

fn sink<'r>(
    printer: &'r mut Printer,
    out: &'r mut Vec<DecodedEvent>,
) -> impl FnMut(Event<'_>) -> Result<(), DecodeError> + 'r {
    move |event| match event {
        Event::Command(node) => printer.apply(&node, out),
        // Unreachable in strict mode; fail closed if that ever changes.
        Event::Opaque { offset, .. } => Err(DecodeError {
            at: offset,
            kind: DecodeErrorKind::UnknownCommand,
        }),
    }
}

impl QlDecoder {
    pub fn new(model: ModelLimits) -> Self {
        Self::with_flaws(model, Flaws::default())
    }

    pub(crate) fn with_flaws(model: ModelLimits, flaws: Flaws) -> Self {
        let failure = (!model.is_consistent()).then_some(DecodeError {
            at: 0,
            kind: DecodeErrorKind::BadModel,
        });
        QlDecoder {
            parser: StreamParser::new(&TABLE, Mode::Strict, STREAM_LIMITS),
            printer: Printer {
                model,
                raster: false,
                cut: false,
                page: None,
                flaws,
            },
            seen: 0,
            failure,
        }
    }

    /// Feeds the next chunk, of any size.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<DecodedEvent>, PushError> {
        if let Some(error) = self.failure {
            let events = Vec::new();
            return Err(PushError { events, error });
        }
        let flaws = self.printer.flaws;
        flaws.when(Flaw::ForgetsPartialCommand, || self.parser.reset());
        self.seen = self.seen.saturating_add(command_stream::widen(bytes.len()));
        let mut out = Vec::new();
        let result = self
            .parser
            .push(bytes, &mut sink(&mut self.printer, &mut out));
        match result {
            Ok(()) => Ok(out),
            Err(e) => {
                let events = flaws.pick(Flaw::DropsEventsOnError, Vec::new(), out);
                let error = self.fail(e);
                Err(PushError { events, error })
            }
        }
    }

    /// The link closed: a half command or a half page is an error. Otherwise the
    /// decoder is as new, ready for another stream.
    pub fn finish(&mut self) -> Result<(), DecodeError> {
        if let Some(e) = self.failure {
            return Err(e);
        }
        let open = self.printer.page.is_some();
        let mut out = Vec::new();
        let result = self.parser.finish(&mut sink(&mut self.printer, &mut out));
        if let Err(e) = result {
            return Err(self.fail(e));
        }
        if open {
            let at = self.seen;
            return Err(self.fail(DecodeError {
                at,
                kind: DecodeErrorKind::Truncated,
            }));
        }
        // The stream is over: no mode carries into the next one, and its
        // offsets start again.
        self.parser.reset();
        self.printer.clear();
        self.seen = 0;
        Ok(())
    }

    fn fail(&mut self, e: DecodeError) -> DecodeError {
        // A failed decoder keeps nothing of the job.
        self.printer.clear();
        self.failure = Some(e);
        e
    }

    /// Forgets everything, including a failure (but not a bad model).
    pub fn reset(&mut self) {
        *self = QlDecoder::with_flaws(self.printer.model, self.printer.flaws);
    }

    /// Lines held for the open page.
    pub fn lines_buffered(&self) -> u32 {
        self.printer.page.as_ref().map_or(0, |p| p.count)
    }

    /// No partial command and no open page, and not failed.
    pub fn is_idle(&self) -> bool {
        self.failure.is_none() && self.parser.buffered() == 0 && self.printer.page.is_none()
    }
}
