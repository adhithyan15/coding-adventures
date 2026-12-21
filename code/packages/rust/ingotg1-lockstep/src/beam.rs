//! # The beam: where the VGA scan is, and what the shader array is told about it
//!
//! The chip has no notion of "now" except the timing brick's two counters. This module restates,
//! **independently of the netlist**, what spec sections 4.1 and 4.6 say those counters mean, so
//! the harness can feed the ISA model the same inputs the netlist's glue derives from `(h', v')`
//! without reading them back from the netlist.
//!
//! ```text
//!   canonical coordinates (h', v'):   h' = 0..799 along a line, v' = 0..524 down the frame
//!
//!   visible window          h' < 640 and v' < 480
//!   hsync (active low pin)  656 <= h' < 752
//!   vsync (active low pin)  490 <= v' < 492
//!   slot   t = h' mod 16                        (also the ROM address)
//!   group  g = (h' div 16 + 1) mod 50           one group AHEAD of the beam (it is computed
//!                                               while the previous one is displayed);
//!                                               the pre-roll h' in 784..799 computes group 0
//!                                               of the NEXT line
//!   line   y = ((v' + 1) div 2)  in the pre-roll, forced to 0 when v' = 524; else v' div 2
//!   frame  f ticks on the clock that leaves (783, 524), unless the hold synchroniser is high
//! ```
//!
//! ## Why this is worth restating
//!
//! If the harness took `g`, `y`, `f` from the netlist, a wrong `y` in the netlist would feed the
//! model the same wrong `y`, and both would agree on a wrong colour. Here the model is fed by
//! this file alone; the netlist is only ever *compared* with it.

/// Clocks per line.
pub const H_TOTAL: u16 = 800;
/// Lines per frame.
pub const V_TOTAL: u16 = 525;
/// Visible columns (canonical `h'`).
pub const H_VISIBLE: u16 = 640;
/// Visible lines (canonical `v'`).
pub const V_VISIBLE: u16 = 480;

/// A position of the scan and the frame counter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Beam {
    /// Canonical column `h'`, `0..800`.
    pub h: u16,
    /// Canonical line `v'`, `0..525`.
    pub v: u16,
    /// The frame counter `f`.
    pub f: u8,
}

impl Beam {
    /// The slot number `t = h' mod 16`.
    pub fn slot(&self) -> u8 {
        (self.h & 15) as u8
    }

    /// True in the pre-roll: `h' div 16 = 49`, so the group computed is the next line's group 0.
    pub fn pre_roll(&self) -> bool {
        self.h >> 4 == 49
    }

    /// The group number the shader array computes now.
    pub fn group(&self) -> u8 {
        if self.pre_roll() {
            0
        } else {
            (self.h >> 4) as u8 + 1
        }
    }

    /// The line number `y` the shader array sees now (low 8 bits).
    pub fn y(&self) -> u8 {
        if self.pre_roll() {
            if self.v == V_TOTAL - 1 {
                0
            } else {
                ((self.v + 1) >> 1) as u8
            }
        } else {
            (self.v >> 1) as u8
        }
    }

    /// True inside the visible window (the display mux passes the colour).
    pub fn active(&self) -> bool {
        self.h < H_VISIBLE && self.v < V_VISIBLE
    }

    /// True while the `hsync_n` pin is low.
    pub fn hsync_low(&self) -> bool {
        (656..752).contains(&self.h)
    }

    /// True while the `vsync_n` pin is low.
    pub fn vsync_low(&self) -> bool {
        (490..492).contains(&self.v)
    }

    /// True at `(783, 524)`: the clock that leaves it ticks `f` (and raises `frm` one clock later).
    pub fn frame_edge(&self) -> bool {
        self.h == 783 && self.v == V_TOTAL - 1
    }

    /// The lane whose colour the display shows at this column: `(h' div 4) mod 4`.
    pub fn display_lane(&self) -> usize {
        usize::from((self.h >> 2) & 3)
    }

    /// The beam one clock later. `hold_s` is the *synchronised* hold: it stops `f` ticking.
    pub fn advance(&self, hold_s: bool) -> Beam {
        let f = if self.frame_edge() && !hold_s {
            self.f.wrapping_add(1)
        } else {
            self.f
        };
        let (h, v) = if self.h == H_TOTAL - 1 {
            (0, if self.v == V_TOTAL - 1 { 0 } else { self.v + 1 })
        } else {
            (self.h + 1, self.v)
        };
        Beam { h, v, f }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_groups_and_the_pre_roll() {
        let b = |h, v| Beam { h, v, f: 0 };
        assert_eq!(b(0, 0).slot(), 0);
        assert_eq!(b(15, 0).slot(), 15);
        assert_eq!(b(0, 0).group(), 1);
        assert_eq!(b(783, 0).group(), 49);
        assert!(!b(783, 0).pre_roll());
        assert!(b(784, 0).pre_roll());
        assert_eq!(b(784, 0).group(), 0);
        assert_eq!(b(799, 3).group(), 0);
    }

    #[test]
    fn y_leads_by_one_line_in_the_pre_roll_and_wraps_at_the_frame() {
        let b = |h, v| Beam { h, v, f: 0 };
        assert_eq!(b(100, 7).y(), 3);
        assert_eq!(b(100, 8).y(), 4);
        assert_eq!(b(790, 7).y(), 4, "the next line is 8, y = 4");
        assert_eq!(b(790, 8).y(), 4, "the next line is 9, y = 4");
        assert_eq!(
            b(790, 524).y(),
            0,
            "the next line is line 0 of the next frame"
        );
        assert_eq!(b(100, 500).y(), 250);
        assert_eq!(b(100, 520).y(), 4, "260 mod 256");
    }

    #[test]
    fn the_windows_and_pulses_of_section_4_1() {
        let b = |h, v| Beam { h, v, f: 0 };
        assert!(b(639, 479).active());
        assert!(!b(640, 0).active());
        assert!(!b(0, 480).active());
        assert!(!b(655, 0).hsync_low());
        assert!(b(656, 0).hsync_low());
        assert!(b(751, 0).hsync_low());
        assert!(!b(752, 0).hsync_low());
        assert!(!b(0, 489).vsync_low());
        assert!(b(0, 490).vsync_low());
        assert!(b(0, 491).vsync_low());
        assert!(!b(0, 492).vsync_low());
        assert_eq!(b(4, 0).display_lane(), 1);
        assert_eq!(b(15, 0).display_lane(), 3);
        assert_eq!(b(16, 0).display_lane(), 0);
    }

    #[test]
    fn advance_wraps_the_line_the_frame_and_ticks_f_unless_held() {
        let at = |h, v, f| Beam { h, v, f };
        assert_eq!(at(5, 5, 9).advance(false), at(6, 5, 9));
        assert_eq!(at(799, 5, 9).advance(false), at(0, 6, 9));
        assert_eq!(at(799, 524, 9).advance(false), at(0, 0, 9));
        assert_eq!(at(783, 524, 9).advance(false), at(784, 524, 10));
        assert_eq!(at(783, 524, 9).advance(true), at(784, 524, 9));
        assert_eq!(at(783, 524, 255).advance(false), at(784, 524, 0));
        assert_eq!(at(783, 523, 9).advance(false), at(784, 523, 9));
    }
}
