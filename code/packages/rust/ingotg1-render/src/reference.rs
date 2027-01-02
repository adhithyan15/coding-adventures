//! # The reference image and the pixel-exact comparison
//!
//! Spec section 8 defines each golden colour as a closed form of `(x, y, f)`, and the reference
//! image of frame `f` is that form evaluated at every pixel. The closed form is
//! [`ingotg1_isa::reference::closed_form`], which is hand-written integer code and **not** a call
//! into the ISA model, so it stays an independent oracle for the netlist. This module only maps
//! pixels to shader coordinates and compares.
//!
//! ## Pixel to shader coordinates
//!
//! With four lanes and a budget of 16 clocks per group (spec 4.2), one shader pixel is four
//! screen pixels wide and two screen lines high:
//!
//! ```text
//!   x = screen_col >> 2     (0..159)        y = screen_row >> 1     (0..239)
//! ```
//!
//! ## What the comparison counts
//!
//! [`compare`] visits every one of the 640 x 480 pixels. A pixel is either **checked** (the
//! recovered colour equals the closed form) or a **mismatch**. The only exclusion is the
//! start-up exception of spec 4.6: for frame 0 from reset, the 32 colour clocks at the start of
//! line 0 are not compared, and the report counts them as `excluded`. Nothing else is excluded.

use ingotg1_isa::reference::{closed_form, Golden};

use crate::recover::{Frame, HEIGHT, WIDTH};
use crate::timing::STARTUP_EXCLUDED;

/// Screen columns per shader pixel with four lanes: the group is 16 clocks, 4 pixels per lane.
pub const COLUMNS_PER_SHADER_PIXEL: usize = 4;
/// Screen rows per shader line (the shader is two lines high, spec 8).
pub const ROWS_PER_SHADER_LINE: usize = 2;

/// The closed-form image of golden `g` in frame `f` (`f` is the counter value, taken mod 256).
pub fn expected(g: Golden, f: u8) -> Frame {
    let mut colours = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let sx = (x / COLUMNS_PER_SHADER_PIXEL) as u8;
            let sy = (y / ROWS_PER_SHADER_LINE) as u8;
            colours.push(closed_form(g, sx, sy, f));
        }
    }
    Frame { colours }
}

/// One pixel that differs from the closed form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// Screen column.
    pub x: usize,
    /// Screen row.
    pub y: usize,
    /// The colour the pins showed.
    pub got: u8,
    /// The colour the closed form gives.
    pub want: u8,
}

/// The result of comparing a recovered frame with the reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// Pixels compared and equal.
    pub checked: usize,
    /// Pixels not compared, because of the start-up exception.
    pub excluded: usize,
    /// Pixels compared and different, in raster order.
    pub mismatches: Vec<Mismatch>,
}

impl Comparison {
    /// True when every compared pixel matches (the start-up exclusion is not a mismatch).
    pub fn is_exact(&self) -> bool {
        self.mismatches.is_empty()
    }
}

/// Compare `got` with `want` pixel by pixel. With `startup` set (frame 0 from reset), the first
/// [`STARTUP_EXCLUDED`] pixels of line 0 are excluded and counted, and nothing else is.
pub fn compare(got: &Frame, want: &Frame, startup: bool) -> Comparison {
    let mut checked = 0;
    let mut excluded = 0;
    let mut mismatches = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            if startup && y == 0 && x < STARTUP_EXCLUDED {
                excluded += 1;
                continue;
            }
            let (g, w) = (got.at(x, y), want.at(x, y));
            if g == w {
                checked += 1;
            } else {
                mismatches.push(Mismatch {
                    x,
                    y,
                    got: g,
                    want: w,
                });
            }
        }
    }
    Comparison {
        checked,
        excluded,
        mismatches,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference of S1 is solid red everywhere; S2 at x = 80 is 80 mod 64 = 16.
    #[test]
    fn the_reference_uses_the_shader_coordinates() {
        let s1 = expected(Golden::S1, 0);
        assert!(s1.colours.iter().all(|&c| c == 48));
        let s2 = expected(Golden::S2, 0);
        assert_eq!(
            s2.at(80, 0),
            20,
            "screen column 80 is shader column 80 >> 2 = 20"
        );
        assert_eq!(s2.at(4, 0), 1, "screen column 4 is shader column 1");
        assert_eq!(s2.at(3, 0), 0, "screen columns 0..4 share shader column 0");
        // Rows: two screen lines per shader line.
        let s4 = expected(Golden::S4, 0);
        assert_eq!(s4.at(0, 1), s4.at(0, 0));
        assert_eq!(s4.at(0, 2), 1, "row 2 is shader row 1: 0 XOR 1");
    }

    /// The frame counter enters only S5, and it wraps through mod 256.
    #[test]
    fn only_the_animated_shader_depends_on_f() {
        let a = expected(Golden::S5, 0);
        let b = expected(Golden::S5, 1);
        assert_ne!(a, b);
        assert_eq!(expected(Golden::S2, 0), expected(Golden::S2, 77));
    }

    /// Identical frames are exact and fully checked; the exclusion counts exactly 32 pixels and
    /// only in line 0; one changed pixel is one mismatch with its coordinates.
    #[test]
    fn compare_counts_checked_excluded_and_mismatches() {
        let want = expected(Golden::S3, 5);
        let same = compare(&want, &want, false);
        assert!(same.is_exact());
        assert_eq!(same.checked, WIDTH * HEIGHT);
        assert_eq!(same.excluded, 0);

        let mut got = want.clone();
        got.colours[WIDTH * 3 + 7] ^= 1;
        let diff = compare(&got, &want, false);
        assert!(!diff.is_exact());
        assert_eq!(diff.mismatches.len(), 1);
        let m = &diff.mismatches[0];
        assert_eq!((m.x, m.y), (7, 3));
        assert_eq!(m.got, got.at(7, 3));
        assert_eq!(m.want, want.at(7, 3));

        // The start-up exception hides exactly the first 32 pixels of line 0, and no more.
        let mut dirty = want.clone();
        dirty.colours[31] ^= 2;
        dirty.colours[32] ^= 2;
        let excl = compare(&dirty, &want, true);
        assert_eq!(excl.excluded, STARTUP_EXCLUDED);
        assert_eq!(excl.mismatches.len(), 1, "pixel 32 is compared");
        assert_eq!(excl.mismatches[0].x, 32);
        assert_eq!(
            excl.checked + excl.excluded + excl.mismatches.len(),
            WIDTH * HEIGHT
        );
    }
}
