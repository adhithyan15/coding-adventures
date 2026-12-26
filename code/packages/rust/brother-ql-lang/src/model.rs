//! What one printer model can do, as data the caller passes in.
//!
//! The rules of the language ("the declared line count must match") are the same
//! across the family; the *numbers* in them are not. So no validator, parser,
//! writer or decoder here holds a number of its own: each is handed a
//! [`ModelLimits`].
//!
//! ```text
//!   head (line_bytes * 8 pins), stream bit 0 first
//!   |<- right_pins ->|<------------ print_pins ------------>|<- rest ->|
//!                     only these may print black
//! ```

/// One continuous tape width and the pins that lie on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tape {
    pub width_mm: u8,
    /// Unused pins before the print area (stream bit 0 end).
    pub right_pins: u16,
    /// Pins that lie on the tape.
    pub print_pins: u16,
}

/// The bounds one model imposes on a job.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ModelLimits {
    /// Bytes in one raster line; the head has eight times as many pins. The
    /// line command counts in one byte, hence `u8`.
    pub line_bytes: u8,
    /// Fewest and most raster lines of one page.
    pub min_lines: u32,
    pub max_lines: u32,
    /// Feed margin range, in dots.
    pub min_margin: u16,
    pub max_margin: u16,
    /// Zero bytes a job must begin with, and the most it may.
    pub min_invalidate: u32,
    pub max_invalidate: u32,
    /// Most pages (copies counted) in one job.
    pub max_pages: u32,
    /// The tapes this model takes.
    pub tapes: &'static [Tape],
}

/// No model may ask for more lines than this: it keeps one page's buffer
/// (at most 255 bytes a line) bounded whatever the caller passes.
pub const LINE_CEILING: u32 = 1_000_000;
/// The longest preamble a model may demand or allow.
pub const INVALIDATE_CEILING: u32 = 1 << 20;
/// No model may allow more pages in one job than this.
pub const PAGE_CEILING: u32 = 100_000;

macro_rules! tape {
    ($w:literal, $right:literal, $print:literal) => {
        Tape {
            width_mm: $w,
            right_pins: $right,
            print_pins: $print,
        }
    };
}

/// PRN04's table for the 720-pin model. Only 62 mm is verified on hardware.
const QL_800_TAPES: &[Tape] = &[
    tape!(12, 29, 106),
    tape!(29, 6, 306),
    tape!(38, 12, 413),
    tape!(50, 12, 554),
    tape!(54, 0, 590),
    tape!(62, 12, 696),
];

impl ModelLimits {
    /// The QL-800 (PRN04). It is offered, not assumed: pass it in.
    pub const QL_800: ModelLimits = ModelLimits {
        line_bytes: 90,
        min_lines: 150,
        max_lines: 11_811,
        min_margin: 35,
        max_margin: 1500,
        min_invalidate: 400,
        max_invalidate: 4096,
        max_pages: 999,
        tapes: QL_800_TAPES,
    };

    /// The tape of this width, if the model takes it.
    pub fn tape(&self, width_mm: u8) -> Option<Tape> {
        self.tapes.iter().copied().find(|t| t.width_mm == width_mm)
    }

    /// Do the numbers agree with one another? Every consumer refuses a model
    /// for which this is false: a wrong table must not become a permissive one.
    pub fn is_consistent(&self) -> bool {
        let pins = u32::from(self.line_bytes).saturating_mul(8);
        self.line_bytes > 0
            && self.min_lines > 0
            && self.min_lines <= self.max_lines
            && self.max_lines <= LINE_CEILING
            && self.min_margin <= self.max_margin
            && self.max_invalidate > 0
            && self.min_invalidate <= self.max_invalidate
            && self.max_invalidate <= INVALIDATE_CEILING
            && self.max_pages > 0
            && self.max_pages <= PAGE_CEILING
            && !self.tapes.is_empty()
            && self.tapes.iter().all(|t| {
                t.print_pins > 0
                    && u32::from(t.right_pins).saturating_add(u32::from(t.print_pins)) <= pins
            })
    }
}

/// Is every black dot of `line` on a pin that the tape covers?
pub fn inside_print_area(line: &[u8], tape: Tape) -> bool {
    let first = usize::from(tape.right_pins);
    let end = first.saturating_add(usize::from(tape.print_pins));
    (0usize..).zip(line).all(|(i, &byte)| {
        (0usize..8).all(|bit| {
            let pin = i.saturating_mul(8).saturating_add(bit);
            byte & (0x80u8 >> bit) == 0 || (first <= pin && pin < end)
        })
    })
}
