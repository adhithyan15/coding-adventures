//! Strict validation of a whole print job, a chunk at a time.

use command_stream::order::Machine;
use command_stream::record::uint_at;
use command_stream::stream::{Event, Mode, Node, StreamParser};
use command_stream::validate::{JobSummary, JobValidator, RuleId, ValidationError};
use command_stream::{Error, ErrorKind};

use crate::flaw::{Flaw, Flaws};
use crate::model::{inside_print_area, ModelLimits, Tape};
use crate::table::*;
use crate::Status;

/// The print-information flags for media type (`02`) and width (`04`).
const MEDIA_VALID: u64 = 0x06;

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
/// The injected [`ModelLimits`] contradict themselves; nothing is accepted.
pub const MODEL_RULE: RuleId = RuleId("QL-MODEL");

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
    /// The bounds of the printer the job is for.
    pub model: ModelLimits,
    /// The loaded tape from the status reply, if it could be read.
    pub loaded: Option<Loaded>,
    /// Pages times copies.
    pub pages: u32,
}

/// The job rules. Never holds the job: counters and one partial command.
struct Rules {
    model: ModelLimits,
    loaded: Option<Loaded>,
    /// `None` when reading a job whose page count is not known in advance.
    expected_pages: Option<u32>,
    machine: Machine,
    pages: u32,
    lines: u64,
    tape: Option<Tape>,
    auto_cut: bool,
    index: u32,
    flaws: Flaws,
}

impl Rules {
    fn check(&mut self, node: &Node<'_>) -> Result<(), ValidationError> {
        let index = self.index;
        self.index = index.saturating_add(1);
        let flaws = self.flaws;
        // Every refusal goes through here, so a test can switch one rule off.
        let fail = |rule, cause| {
            let refusal = Err(ValidationError {
                at: node.offset,
                command_index: index,
                rule,
                cause,
            });
            flaws.pick(Flaw::SkipRule(rule), Ok(()), refusal)
        };
        let value = |i| uint_at(&node.values, i).unwrap_or(0);
        let model = flaws.pick(Flaw::BuiltInModel, ModelLimits::QL_800, self.model);

        if matches!(
            node.id,
            STATUS_REQUEST | NOTIFY_MODE | COMPRESSION | ZERO_LINE
        ) {
            return fail(V10, Some(ErrorKind::WrongOrder { id: node.id }));
        }
        let before = self.machine.state();
        if let Err(kind) = self.machine.step(node.id, &node.values) {
            let rule = match kind {
                ErrorKind::CountMismatch { .. } => V2,
                _ if self.machine.is_complete() => V7,
                _ if before <= 1 => V1,
                _ => ORDER_RULE,
            };
            fail(rule, Some(kind))?;
        }
        match node.id {
            INVALIDATE
                if !(u64::from(model.min_invalidate)..=u64::from(model.max_invalidate))
                    .contains(&node.len) =>
            {
                fail(V1, None)?
            }
            PRINT_INFO => {
                let (kind, width, length, page) = (value(1), value(2), value(3), value(5));
                let width = u8::try_from(width).unwrap_or(0);
                self.tape = model.tape(width);
                let loaded = self.loaded;
                // A validator that was told of no loaded tape needs the job to
                // mark its media type and width valid. Reading a job back
                // (`expected_pages` is `None`) judges its form only.
                let unchecked = self.expected_pages.is_some()
                    && loaded.is_none()
                    && value(0) & MEDIA_VALID != MEDIA_VALID;
                if unchecked
                    || !matches!(kind, 0x0A | 0x4A)
                    || length != 0
                    || self.tape.is_none()
                    || loaded.is_some_and(|l| !l.is_continuous() || l.width_mm != width)
                {
                    fail(V5, None)?;
                }
                // Refused as the page opens, before any of it is taken.
                if self.pages >= model.max_pages {
                    fail(V8, None)?;
                }
                if page != u64::from(self.pages > 0) {
                    fail(V6, None)?;
                }
                if !(u64::from(model.min_lines)..=u64::from(model.max_lines)).contains(&value(4)) {
                    fail(V4, None)?;
                }
                self.auto_cut = false;
            }
            VARIOUS_MODE => self.auto_cut = value(0) & 0x40 != 0,
            CUT_EVERY if !self.auto_cut => fail(V9, None)?,
            MARGIN
                if !(u64::from(model.min_margin)..=u64::from(model.max_margin))
                    .contains(&value(0)) =>
            {
                fail(V9, None)?
            }
            RASTER_LINE => {
                if node.payload.len() != usize::from(model.line_bytes)
                    || !self
                        .tape
                        .is_some_and(|t| inside_print_area(node.payload, t))
                {
                    fail(V3, None)?;
                }
                self.lines = self.lines.saturating_add(1);
                // Stop at the first line too many, not at the end of the
                // page. The declared count is already within the model's
                // bounds, so this bounds the page too.
                let (expected, got) = (self.machine.register(0), self.machine.register(1));
                if got > expected {
                    fail(V2, Some(ErrorKind::CountMismatch { expected, got }))?;
                }
            }
            PRINT | PRINT_FEED => {
                self.pages = self.pages.saturating_add(1);
                let last = node.id == PRINT_FEED;
                if let Some(expected) = self.expected_pages {
                    // Also refuses any page when no page is expected.
                    if last != (self.pages >= expected) || self.pages > expected {
                        fail(V8, None)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// The strict parser and the rules together. The validator and
/// [`Job::parse`](crate::Job::parse) are both this, so there is one judge.
pub(crate) struct Engine {
    parser: StreamParser,
    rules: Rules,
    bytes: u64,
    failure: Option<ValidationError>,
}

/// Judges each command, then hands it to `keep`.
fn sink<'r>(
    rules: &'r mut Rules,
    keep: &'r mut dyn FnMut(&Node<'_>),
) -> impl FnMut(Event<'_>) -> Result<(), ValidationError> + 'r {
    move |event| match event {
        Event::Command(node) => {
            rules.check(&node)?;
            keep(&node);
            Ok(())
        }
        // Unreachable in strict mode; fail closed if that ever changes.
        Event::Opaque { offset, .. } => Err(ValidationError {
            at: offset,
            command_index: rules.index,
            rule: V11,
            cause: Some(ErrorKind::UnknownCommand),
        }),
    }
}

impl Engine {
    pub(crate) fn new(
        model: ModelLimits,
        loaded: Option<Loaded>,
        expected_pages: Option<u32>,
        flaws: Flaws,
    ) -> Self {
        let failure = (!model.is_consistent()).then_some(ValidationError {
            at: 0,
            command_index: 0,
            rule: MODEL_RULE,
            cause: None,
        });
        Engine {
            parser: StreamParser::new(&TABLE, Mode::Strict, LIMITS),
            rules: Rules {
                model,
                loaded,
                expected_pages,
                machine: Machine::new(&ORDER),
                pages: 0,
                lines: 0,
                tape: None,
                auto_cut: false,
                index: 0,
                flaws,
            },
            bytes: 0,
            failure,
        }
    }

    fn fresh(&self) -> Self {
        let r = &self.rules;
        Engine::new(r.model, r.loaded, r.expected_pages, r.flaws)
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
        let flaws = self.rules.flaws;
        flaws.when(Flaw::NotSticky, || *self = self.fresh());
        e
    }

    pub(crate) fn push(
        &mut self,
        bytes: &[u8],
        keep: &mut dyn FnMut(&Node<'_>),
    ) -> Result<(), ValidationError> {
        if let Some(e) = self.failure {
            return Err(e);
        }
        let result = self.parser.push(bytes, &mut sink(&mut self.rules, keep));
        self.bytes = self
            .bytes
            .saturating_add(command_stream::widen(bytes.len()));
        result.map_err(|e| self.record(e))
    }

    pub(crate) fn finish(
        &mut self,
        keep: &mut dyn FnMut(&Node<'_>),
    ) -> Result<JobSummary, ValidationError> {
        if let Some(e) = self.failure {
            return Err(e);
        }
        let finished = self.parser.finish(&mut sink(&mut self.rules, keep));
        if let Err(e) = finished {
            return Err(self.record(e));
        }
        let rule = if self.rules.pages > 0 { V7 } else { V1 };
        // A skipped count or order rule leaves the machine short of its end
        // too, so that mutant forgets this as well.
        let flaws = self.rules.flaws;
        let complete = [rule, V2, ORDER_RULE]
            .iter()
            .fold(self.rules.machine.is_complete(), |done, &r| {
                flaws.pick(Flaw::SkipRule(r), true, done)
            });
        if !complete {
            let e = Error::new(self.bytes, ErrorKind::Truncated);
            return Err(self.record(ValidationError { rule, ..e.into() }));
        }
        let summary = JobSummary {
            pages: self.rules.pages,
            raster_lines: self.rules.lines,
            bytes: self.bytes,
            media_checked: self.rules.loaded.is_some(),
        };
        // A finished engine is done; a reset starts the next job.
        self.failure = Some(ValidationError {
            at: self.bytes,
            command_index: self.rules.index,
            rule: RuleId::PARSE,
            cause: Some(ErrorKind::Failed),
        });
        Ok(summary)
    }
}

/// The strict validator a print session gates its bytes through.
pub struct QlValidator {
    engine: Engine,
}

impl QlValidator {
    pub fn new(expect: Expectations) -> Self {
        Self::with_flaws(expect, Flaws::default())
    }

    pub(crate) fn with_flaws(expect: Expectations, flaws: Flaws) -> Self {
        QlValidator {
            engine: Engine::new(expect.model, expect.loaded, Some(expect.pages), flaws),
        }
    }
}

impl JobValidator for QlValidator {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        self.engine.push(bytes, &mut |_| {})
    }

    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        self.engine.finish(&mut |_| {})
    }

    fn reset(&mut self) {
        self.engine = self.engine.fresh();
    }
}
