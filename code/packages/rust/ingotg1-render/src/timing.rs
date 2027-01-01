//! # Beam timing: the clocks of one VGA frame
//!
//! The chip has **one clock**, the pixel clock (spec section 4.1), so one clock is one screen
//! pixel on the active part of a line. The beam walks a frame in this order, and the numbers
//! below are the VESA 640x480 at 60 Hz mode of spec section 4.1:
//!
//! ```text
//!   one line = 800 clocks:   |<---- 640 active ---->|<- 16 ->|<------ 96 sync ------>|<- 48 ->|
//!                            ^                             ^                                 ^
//!                            h = 0                       h = 656 (hsync_n goes low)        h = 799
//!
//!   one frame = 525 lines:   |<-- 480 visible lines -->|<- 10 ->|<- 2 ->|<------ 33 ->------>|
//!                            ^                         ^ v = 490: vsync_n goes low, 2 lines
//!                            v = 0
//!
//!   one frame = 800 x 525 = 420,000 clocks; the frame counter f ticks once per frame.
//! ```
//!
//! ## Where the clock numbers come from
//!
//! The renderer never reads the chip's internal `h` and `v` to place a pixel. It reads the
//! **pins** (`uo_out`) and counts from the sync pulses it finds there. The constants of this
//! module are used only to *check* what the pins show (a pulse in the wrong place is an error),
//! and to know where to start a run:
//!
//! | constant | value | derived as |
//! |---|---:|---|
//! | [`H_ACTIVE`] | 640 | screen columns |
//! | [`LINE_CLOCKS`] | 800 | 640 + 16 + 96 + 48 |
//! | [`HSYNC_OFFSET`] | 656 | first clock of the hsync pulse in a line: 640 + 16 |
//! | [`V_ACTIVE`] | 480 | screen rows |
//! | [`VSYNC_LINE`] | 490 | 480 + 10: the first line of the vsync pulse |
//! | [`FRAME_LINES`] | 525 | 480 + 10 + 2 + 33 |
//! | [`FRAME_CLOCKS`] | 420,000 | 800 x 525 |
//!
//! ## The start-up exception (spec 4.6)
//!
//! After reset the first **32 clocks** of line 0 of the first frame are not the shader's
//! colour: the pre-roll that would compute group 0 never ran (spec 4.5 and 4.6). The renderer
//! excludes exactly those 32 **colour** clocks of frame 0 when it compares, and nothing else.
//! Sync is not excluded. [`STARTUP_EXCLUDED`] is that count.
//!
//! ## The seek point
//!
//! To render frame `f` without simulating the frames before it, the renderer uses
//! `TopGpu::seek` to write the counters to a **pre-roll** point: canonical `h = 770` of the
//! last line of the previous frame (`v = 524`), with the frame counter set to `f - 1`. The
//! counter ticks `f` at `(783, 524)`, so the frame that follows shows `f` (this is the same
//! arithmetic that makes frame 256 show `f = 0`, the wrap). From `h = 770` the chip has 30
//! clocks, nearly two groups, to compute group 0 of the frame's first line before it is displayed,
//! which is the pre-roll that the reset path lacks. [`SEEK_LEAD`] is those 30 clocks.
//!
//! ```text
//!   seek point (v = 524)                                 frame line 0 (v = 0)
//!   h: 770 ........ 783 784 ........ 799 | 0 1 2 ...
//!       |<--- 30 clocks: pre-roll ---->|  |<- first displayed pixel
//!   f ticks here -----^                   (sample index 30 of a capture from the seek point)
//! ```

/// Visible columns per line.
pub const H_ACTIVE: usize = 640;
/// Front porch, in clocks, between the last visible column and the hsync pulse.
pub const H_FRONT: usize = 16;
/// Hsync pulse width, in clocks.
pub const H_SYNC: usize = 96;
/// Back porch, in clocks, between the hsync pulse and the first visible column.
pub const H_BACK: usize = 48;
/// Clocks per line: 640 + 16 + 96 + 48.
pub const LINE_CLOCKS: usize = H_ACTIVE + H_FRONT + H_SYNC + H_BACK;
/// Clock within a line at which hsync goes low: 640 + 16.
pub const HSYNC_OFFSET: usize = H_ACTIVE + H_FRONT;
/// Visible lines per frame.
pub const V_ACTIVE: usize = 480;
/// Front porch, in lines, between the last visible line and the vsync pulse.
pub const V_FRONT: usize = 10;
/// Vsync pulse width, in lines.
pub const V_SYNC: usize = 2;
/// Back porch, in lines.
pub const V_BACK: usize = 33;
/// Lines per frame: 480 + 10 + 2 + 33.
pub const FRAME_LINES: usize = V_ACTIVE + V_FRONT + V_SYNC + V_BACK;
/// First line of the vsync pulse: 480 + 10.
pub const VSYNC_LINE: usize = V_ACTIVE + V_FRONT;
/// Clocks per frame: 800 x 525 = 420,000.
pub const FRAME_CLOCKS: usize = LINE_CLOCKS * FRAME_LINES;
/// The start-up exception of spec 4.6: colour clocks 0..32 of frame 0 after reset.
pub const STARTUP_EXCLUDED: usize = 32;
/// The seek point: canonical `h` of the pre-roll, on the last line of the previous frame.
pub const SEEK_H: u64 = 770;
/// The seek point: the last line of the previous frame.
pub const SEEK_V: u64 = (FRAME_LINES - 1) as u64;
/// Clocks from the seek point to the start of the frame's line 0: `800 - 770 = 30`, nearly two
/// groups of 16 clocks.
pub const SEEK_LEAD: usize = LINE_CLOCKS - SEEK_H as usize;
/// Samples in a capture that starts at the seek point and covers one whole frame: the 30
/// pre-roll clocks, then 420,000 clocks of the frame.
pub const SEEK_CAPTURE: usize = SEEK_LEAD + FRAME_CLOCKS;

#[cfg(test)]
mod tests {
    use super::*;

    /// The derived numbers agree with the spec's table (section 4.1): 800 and 525 and 420,000.
    #[test]
    fn the_derived_constants_match_the_vesa_table() {
        assert_eq!(LINE_CLOCKS, 800);
        assert_eq!(FRAME_LINES, 525);
        assert_eq!(FRAME_CLOCKS, 420_000);
        assert_eq!(HSYNC_OFFSET, 656);
        assert_eq!(VSYNC_LINE, 490);
        assert_eq!(STARTUP_EXCLUDED, 32);
    }

    /// The seek point is 30 clocks before the start of line 0 of the next frame, and
    /// the capture length covers that lead and one whole frame.
    #[test]
    fn the_seek_point_is_30_clocks_before_line_zero() {
        assert_eq!(SEEK_LEAD, 30);
        assert_eq!(SEEK_H as usize + SEEK_LEAD, LINE_CLOCKS);
        assert_eq!(SEEK_CAPTURE, 420_030);
        assert_eq!(SEEK_V, 524);
    }
}
