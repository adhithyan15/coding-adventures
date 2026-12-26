//! Strict validation of a whole print job, a chunk at a time.

use command_stream::order::Machine;
use command_stream::record::uint_at;
use command_stream::stream::{Event, Mode, Node, StreamParser};
use command_stream::validate::{JobSummary, JobValidator, RuleId, ValidationError};
use command_stream::{Error, ErrorKind};

use crate::table::*;
use crate::Status;

pub const V1: RuleId = RuleId("QL-V1");
pub const V2: RuleId = RuleId("QL-V2");
pub const V3: RuleId = RuleId("QL-V3");
pub const V4: RuleId = RuleId("QL-V4");
pub const V5: RuleId = RuleId("QL-V5");
pub const V6: RuleId = RuleId("QL-V6");
pub const V7: RuleId = RuleId("QL-V7");
pub const V8: RuleId = RuleId("QL-V8");
pub const V9: RuleId = RuleId("QL-V9");
pub const V10: RuleId = RuleId("QL-V10");
pub const V11: RuleId = RuleId("QL-V11");
pub const ORDER_RULE: RuleId = RuleId("QL-ORDER");

pub const MIN_INVALIDATE: u64 = 400;
pub const MIN_LINES: u64 = 150;
pub const MAX_LINES: u64 = 11_811;

/// What the printer says is loaded: the status reply's media type byte and
/// width. Both together or neither: a width alone cannot tell die-cut labels
/// from continuous tape.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Loaded {
    /// Status byte 11: `0A`/`4A` continuous, `0B`/`4B` die-cut, `00` none.
    pub media: u8,
    pub width_mm: u8,
}

impl Loaded {
    /// Continuous tape of this width.
    pub const fn continuous(width_mm: u8) -> Loaded {
        Loaded {
            media: 0x0A,
            width_mm,
        }
    }

    /// What a status reply says.
    pub const fn from_status(status: &Status) -> Loaded {
        Loaded {
            media: status.media,
            width_mm: status.width_mm,
        }
    }

    const fn is_continuous(self) -> bool {
        matches!(self.media, 0x0A | 0x4A)
    }
}

/// What the application knows about the job before it is sent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Expectations {
    /// The loaded tape from the status reply, if it could be read.
    pub loaded: Option<Loaded>,
    /// Pages times copies.
    pub pages: u32,
}

/// The job rules. Never holds the job: counters and one partial command.
pub struct Rules {
    expect: Expectations,
    machine: Machine,
    pages: u32,
    lines: u64,
    width: u8,
    auto_cut: bool,
    index: u32,
}

impl Rules {
    fn new(expect: Expectations) -> Self {
        Rules {
            expect,
            machine: Machine::new(&ORDER),
            pages: 0,
            lines: 0,
            width: 0,
            auto_cut: false,
            index: 0,
        }
    }

    fn check(&mut self, node: &Node<'_>) -> Result<(), ValidationError> {
        let index = self.index;
        self.index = index.saturating_add(1);
        let fail = |rule, cause| ValidationError {
            at: node.offset,
            command_index: index,
            rule,
            cause,
        };
        let value = |i| uint_at(&node.values, i).unwrap_or(0);

        if matches!(
            node.id,
            STATUS_REQUEST | NOTIFY_MODE | COMPRESSION | ZERO_LINE
        ) {
            return Err(fail(V10, Some(ErrorKind::WrongOrder { id: node.id })));
        }
        let before = self.machine.state();
        if let Err(kind) = self.machine.step(node.id, &node.values) {
            let rule = match kind {
                ErrorKind::CountMismatch { .. } => V2,
                _ if self.machine.is_complete() => V7,
                _ if before <= 1 => V1,
                _ => ORDER_RULE,
            };
            return Err(fail(rule, Some(kind)));
        }
        match node.id {
            INVALIDATE if node.len < MIN_INVALIDATE => return Err(fail(V1, None)),
            PRINT_INFO => {
                let (kind, width, length, page) = (value(1), value(2), value(3), value(5));
                self.width = u8::try_from(width).unwrap_or(0);
                let loaded = self.expect.loaded;
                if !matches!(kind, 0x0A | 0x4A)
                    || length != 0
                    || media_pins(self.width).is_none()
                    || loaded.is_some_and(|l| !l.is_continuous() || l.width_mm != self.width)
                {
                    return Err(fail(V5, None));
                }
                if page != u64::from(self.pages > 0) {
                    return Err(fail(V6, None));
                }
                if !(MIN_LINES..=MAX_LINES).contains(&value(4)) {
                    return Err(fail(V4, None));
                }
                self.auto_cut = false;
            }
            VARIOUS_MODE => self.auto_cut = value(0) & 0x40 != 0,
            CUT_EVERY if !self.auto_cut => return Err(fail(V9, None)),
            MARGIN if !(35..=1500).contains(&value(0)) => return Err(fail(V9, None)),
            RASTER_LINE => {
                if node.payload.len() != LINE_BYTES || !inside_print_area(node.payload, self.width)
                {
                    return Err(fail(V3, None));
                }
                self.lines = self.lines.saturating_add(1);
                // Stop as soon as the page is too long, not at its end.
                if self.machine.register(1) > MAX_LINES {
                    return Err(fail(V4, None));
                }
            }
            PRINT | PRINT_FEED => {
                self.pages = self.pages.saturating_add(1);
                let last = node.id == PRINT_FEED;
                // Also refuses any page when no page is expected.
                if last != (self.pages >= self.expect.pages) || self.pages > self.expect.pages {
                    return Err(fail(V8, None));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Are all the black dots on pins that the tape covers?
pub fn inside_print_area(line: &[u8], width_mm: u8) -> bool {
    let Some((right, span)) = media_pins(width_mm) else {
        return false;
    };
    let (first, end) = (usize::from(right), usize::from(right.saturating_add(span)));
    (0usize..).zip(line).all(|(i, &byte)| {
        (0usize..8).all(|bit| {
            let pin = i.saturating_mul(8).saturating_add(bit);
            byte & (0x80u8 >> bit) == 0 || (first <= pin && pin < end)
        })
    })
}

/// The strict validator a print session gates its bytes through.
pub struct QlValidator {
    parser: StreamParser,
    rules: Rules,
    bytes: u64,
    failure: Option<ValidationError>,
}

fn sink<'a>(rules: &'a mut Rules) -> impl FnMut(Event<'_>) -> Result<(), ValidationError> + 'a {
    move |event| match event {
        Event::Command(node) => rules.check(&node),
        // Unreachable in strict mode; fail closed if that ever changes.
        Event::Opaque { offset, .. } => Err(ValidationError {
            at: offset,
            command_index: rules.index,
            rule: V11,
            cause: Some(ErrorKind::UnknownCommand),
        }),
    }
}

impl QlValidator {
    pub fn new(expect: Expectations) -> Self {
        QlValidator {
            parser: StreamParser::new(&TABLE, Mode::Strict, LIMITS),
            rules: Rules::new(expect),
            bytes: 0,
            failure: None,
        }
    }

    /// Byte-level failures get a rule id too, and every failure is sticky.
    fn record(&mut self, mut e: ValidationError) -> ValidationError {
        if e.rule == RuleId::PARSE {
            e.command_index = self.rules.index;
            e.rule = match e.cause {
                Some(ErrorKind::UnknownCommand) if self.rules.machine.is_complete() => V7,
                Some(ErrorKind::UnknownCommand) => V11,
                _ => RuleId::PARSE,
            };
        }
        self.failure = Some(e);
        e
    }
}

impl JobValidator for QlValidator {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        if let Some(e) = self.failure {
            return Err(e);
        }
        let result = self.parser.push(bytes, &mut sink(&mut self.rules));
        self.bytes = self
            .bytes
            .saturating_add(command_stream::widen(bytes.len()));
        result.map_err(|e| self.record(e))
    }

    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        if let Some(e) = self.failure {
            return Err(e);
        }
        let finished = self.parser.finish(&mut sink(&mut self.rules));
        if let Err(e) = finished {
            return Err(self.record(e));
        }
        if !self.rules.machine.is_complete() {
            let e = Error::new(self.bytes, ErrorKind::Truncated);
            let rule = if self.rules.pages > 0 { V7 } else { V1 };
            return Err(self.record(ValidationError { rule, ..e.into() }));
        }
        let summary = JobSummary {
            pages: self.rules.pages,
            raster_lines: self.rules.lines,
            bytes: self.bytes,
            media_checked: self.rules.expect.loaded.is_some(),
        };
        // A finished validator is done; `reset` starts the next job.
        self.failure = Some(ValidationError {
            at: self.bytes,
            command_index: self.rules.index,
            rule: RuleId::PARSE,
            cause: Some(ErrorKind::Failed),
        });
        Ok(summary)
    }

    fn reset(&mut self) {
        *self = QlValidator::new(self.rules.expect);
    }
}
