//! # Recovering the image from the pins alone
//!
//! The renderer looks at **only** the `uo_out` byte the chip presents on each clock. It does
//! not read the chip's `h` or `v` counters, and it does not read the shader's registers. So
//! what it returns is what a monitor would see on the cable, and a timing fault on the chip
//! shows up as an error here rather than as a silently shifted picture.
//!
//! The method is the one spec section 9 names, in three steps, and then a full sweep:
//!
//! 1. **Find the vsync pulse.** The first clock where `vsync_n` is low starts the pulse at line
//!    490. The pulse must last exactly two lines (1,600 clocks). Line 0 of the frame therefore
//!    starts 490 lines (`490 x 800` clocks) before it: that is [`find_frame_start`].
//! 2. **Find each hsync pulse.** On every one of the 525 lines (visible lines **and** the
//!    vertical blanking), the **first** clock where `hsync_n` is low must be at offset 656, and
//!    the low run must be exactly 96 clocks. If it is not, the chip's timing is wrong and the
//!    error says where ([`RecoverError::HsyncOffset`], [`RecoverError::HsyncWidth`]).
//! 3. **Take the active window by the porches.** The 640 active clocks of a visible line are the
//!    640 clocks *before* the 16-clock front porch that precedes the pulse, that is, offsets
//!    `0..640` of the line.
//!
//! ## The sweep: every clock of all 525 lines is examined
//!
//! A monitor sees all `525 x 800` clocks, not only the visible ones, so [`recover_frame`] checks
//! every one of them against the mode of spec 4.1 (VESA 640 / 16 / 96 / 48 by 480 / 10 / 2 / 33):
//!
//! | pin | must be | otherwise |
//! |---|---|---|
//! | `hsync_n` | low on offsets `656..752` of every line, high on every other clock | [`RecoverError::HsyncOffset`], [`RecoverError::HsyncWidth`], [`RecoverError::HsyncGlitch`] |
//! | `vsync_n` | low on lines `490..492`, high on every other line | [`RecoverError::VsyncWidth`] (first pulse), [`RecoverError::VsyncMisplaced`] |
//! | the six colour pins | 0 on every clock outside the 640 x 480 active window (offsets `640..800`, and all of lines `480..525`) | [`RecoverError::BlankingColour`] |
//!
//! Inside the active window the colour is whatever the shader made it, so a colour clock there is
//! compared by `crate::reference`, not here. (The 32 start-up clocks of frame 0 are inside the
//! window, so they are colour clocks and are only excluded from that comparison.)
//!
//! ## Truth table of the two sync pins
//!
//! The sync bits are active-low on the pins (`hsync_n`, `vsync_n`), so a pulse is a **zero**:
//!
//! | `uo_out` bit | pin | pulse active when | this module |
//! |---|---|---|---|
//! | bit 7 | `hsync_n` | 0 | [`hsync_low`] |
//! | bit 3 | `vsync_n` | 0 | [`vsync_low`] |
//!
//! ## Why the colour of clock `k` is the pixel at offset `k`
//!
//! Every pin is a **registered** output, so the colour pins and the sync pins are delayed by
//! the same one clock (spec 4.6: `colour_q` and `hs` are both `DFF_R`). Their *relative*
//! timing is therefore exactly the canonical one of the VGA mode, and a pixel is simply the
//! colour sample at its offset from the start of its line.

use crate::colour::colour_of_pins;
use crate::timing::{
    FRAME_LINES, HSYNC_OFFSET, H_ACTIVE, H_SYNC, LINE_CLOCKS, VSYNC_LINE, V_ACTIVE, V_SYNC,
};

/// Visible columns of the frame the renderer produces.
pub const WIDTH: usize = H_ACTIVE;
/// Visible rows of the frame the renderer produces.
pub const HEIGHT: usize = V_ACTIVE;

/// True while the monitor's horizontal sync pulse is on (`hsync_n` low, `uo_out` bit 7).
pub fn hsync_low(uo: u8) -> bool {
    uo & 0x80 == 0
}

/// True while the monitor's vertical sync pulse is on (`vsync_n` low, `uo_out` bit 3).
pub fn vsync_low(uo: u8) -> bool {
    uo & 0x08 == 0
}

/// One frame as the six-bit colour `C` of each pixel, row-major: `colours[y * 640 + x]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// `WIDTH * HEIGHT` colours, each `0..=63`.
    pub colours: Vec<u8>,
}

impl Frame {
    /// The colour of pixel `(x, y)`.
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.colours[y * WIDTH + x]
    }
}

/// Why the pins did not describe a legal frame. Each variant names the clock or the line, so a
/// broken chip fails at the place it broke.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoverError {
    /// No clock of the capture has `vsync_n` low.
    NoVsync,
    /// The vsync pulse is not `2 x 800` clocks long.
    VsyncWidth {
        /// The number of consecutive low clocks found.
        clocks: usize,
    },
    /// The vsync pulse starts too early in the capture for a whole frame before it.
    NoFrameStart {
        /// The sample index at which the pulse starts.
        vsync_at: usize,
    },
    /// The capture ends before the clocks the request needs.
    Short {
        /// The number of samples needed.
        need: usize,
        /// The number of samples captured.
        have: usize,
    },
    /// The first hsync-low clock of a line is not at offset 656 (or there is none).
    HsyncOffset {
        /// The sample index at which the line starts.
        line_start: usize,
        /// The offset of the first low clock in the line, if any.
        found: Option<usize>,
    },
    /// The hsync pulse is not 96 clocks wide.
    HsyncWidth {
        /// The sample index at which the line starts.
        line_start: usize,
        /// The number of low clocks from the pulse start.
        width: usize,
    },
    /// `hsync_n` is low at a clock outside the pulse (an extra pulse or a glitch), after the
    /// pulse itself was found correct.
    HsyncGlitch {
        /// The sample index at which the line starts.
        line_start: usize,
        /// The offset in the line of the first stray low clock.
        offset: usize,
    },
    /// `vsync_n` has the wrong level at a clock: low on a line outside `490..492`, or high on a
    /// line inside it.
    VsyncMisplaced {
        /// The sample index at which the line starts.
        line_start: usize,
        /// The line of the frame (`0..525`).
        line: usize,
        /// The offset in the line of the first wrong clock.
        offset: usize,
        /// The level found: true when `vsync_n` was low.
        low: bool,
    },
    /// A colour pin is non-zero outside the 640 x 480 active window: in the blanking of a
    /// visible line (`640..800`), or anywhere on a line of the vertical blanking (`480..525`).
    BlankingColour {
        /// The sample index at which the line starts.
        line_start: usize,
        /// The offset in the line of the first non-black blanking clock.
        offset: usize,
    },
}

impl std::fmt::Display for RecoverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecoverError::NoVsync => write!(f, "no vsync pulse in the capture"),
            RecoverError::VsyncWidth { clocks } => {
                write!(
                    f,
                    "vsync pulse is {clocks} clocks, expected {}",
                    V_SYNC * LINE_CLOCKS
                )
            }
            RecoverError::NoFrameStart { vsync_at } => {
                write!(
                    f,
                    "vsync at sample {vsync_at} leaves no full frame before it"
                )
            }
            RecoverError::Short { need, have } => {
                write!(f, "capture has {have} samples, {need} needed")
            }
            RecoverError::HsyncOffset { line_start, found } => write!(
                f,
                "line at sample {line_start}: hsync first low at {found:?}, expected {HSYNC_OFFSET}"
            ),
            RecoverError::HsyncWidth { line_start, width } => write!(
                f,
                "line at sample {line_start}: hsync low for {width} clocks, expected {H_SYNC}"
            ),
            RecoverError::HsyncGlitch { line_start, offset } => write!(
                f,
                "line at sample {line_start}: hsync low outside the pulse at offset {offset}"
            ),
            RecoverError::VsyncMisplaced {
                line_start,
                line,
                offset,
                low,
            } => write!(
                f,
                "line {line} (sample {line_start}): vsync is {} at offset {offset}, expected {}",
                if *low { "low" } else { "high" },
                if *low { "high" } else { "low" }
            ),
            RecoverError::BlankingColour { line_start, offset } => write!(
                f,
                "line at sample {line_start}: colour is not black in blanking at offset {offset}"
            ),
        }
    }
}

impl std::error::Error for RecoverError {}

/// The sample index at which **line 0** of the frame in `pins` starts.
///
/// It is the start of the vsync pulse (line 490) minus `490 x 800` clocks. The pulse must be
/// exactly two lines long, which checks the vertical timing of the whole frame in one place.
pub fn find_frame_start(pins: &[u8]) -> Result<usize, RecoverError> {
    let vsync_at = pins
        .iter()
        .position(|&p| vsync_low(p))
        .ok_or(RecoverError::NoVsync)?;
    let clocks = pins[vsync_at..]
        .iter()
        .take_while(|&&p| vsync_low(p))
        .count();
    if clocks != V_SYNC * LINE_CLOCKS {
        return Err(RecoverError::VsyncWidth { clocks });
    }
    vsync_at
        .checked_sub(VSYNC_LINE * LINE_CLOCKS)
        .ok_or(RecoverError::NoFrameStart { vsync_at })
}

/// Check line `line` of the frame (its first clock is sample `line_start`) and, when it is a
/// visible line, append its 640 colours to `out`.
///
/// Every one of the 800 clocks is examined: hsync low exactly on `656..752`, vsync low exactly
/// when `line` is in `490..492`, and colour black outside the active window. A pulse shifted by
/// one clock is an error and not a one-pixel slide of the picture.
pub fn recover_line(
    pins: &[u8],
    line_start: usize,
    line: usize,
    out: &mut Vec<u8>,
) -> Result<(), RecoverError> {
    let end = line_start + LINE_CLOCKS;
    if end > pins.len() {
        return Err(RecoverError::Short {
            need: end,
            have: pins.len(),
        });
    }
    let samples = &pins[line_start..end];
    let first = samples.iter().position(|&p| hsync_low(p));
    if first != Some(HSYNC_OFFSET) {
        return Err(RecoverError::HsyncOffset {
            line_start,
            found: first,
        });
    }
    let width = samples[HSYNC_OFFSET..]
        .iter()
        .take_while(|&&p| hsync_low(p))
        .count();
    if width != H_SYNC {
        return Err(RecoverError::HsyncWidth { line_start, width });
    }
    // The pulse is right; any other low clock is a stray one (only offsets after the pulse are
    // left, because the first low clock was the pulse start).
    if let Some(offset) = samples
        .iter()
        .enumerate()
        .position(|(o, &p)| hsync_low(p) && !(HSYNC_OFFSET..HSYNC_OFFSET + H_SYNC).contains(&o))
    {
        return Err(RecoverError::HsyncGlitch { line_start, offset });
    }
    // Vsync: low on every clock of lines 490..492 and on no other clock.
    let want_low = (VSYNC_LINE..VSYNC_LINE + V_SYNC).contains(&line);
    if let Some(offset) = samples.iter().position(|&p| vsync_low(p) != want_low) {
        return Err(RecoverError::VsyncMisplaced {
            line_start,
            line,
            offset,
            low: !want_low,
        });
    }
    // Colour: black outside the active window.
    let visible = line < V_ACTIVE;
    let blank_from = if visible { H_ACTIVE } else { 0 };
    if let Some(offset) = samples[blank_from..]
        .iter()
        .position(|&p| colour_of_pins(p) != 0)
    {
        return Err(RecoverError::BlankingColour {
            line_start,
            offset: blank_from + offset,
        });
    }
    if visible {
        out.extend(samples[..H_ACTIVE].iter().map(|&p| colour_of_pins(p)));
    }
    Ok(())
}

/// Recover a whole frame from a capture that starts at or before the frame's line 0, checking
/// all 525 lines of 800 clocks (see the module doc for what each must show).
///
/// The capture must hold the frame from line 0 to the last line of the vertical blanking
/// (`FRAME_LINES x 800` clocks from line 0). Its own start may be earlier (the pre-roll of a
/// seeked run) or exactly at line 0 (a run from reset).
pub fn recover_frame(pins: &[u8]) -> Result<Frame, RecoverError> {
    let start = find_frame_start(pins)?;
    let need = start + FRAME_LINES * LINE_CLOCKS;
    if pins.len() < need {
        return Err(RecoverError::Short {
            need,
            have: pins.len(),
        });
    }
    let mut colours = Vec::with_capacity(WIDTH * HEIGHT);
    for line in 0..FRAME_LINES {
        recover_line(pins, start + line * LINE_CLOCKS, line, &mut colours)?;
    }
    Ok(Frame { colours })
}
