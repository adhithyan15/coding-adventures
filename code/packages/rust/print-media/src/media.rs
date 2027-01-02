//! The medium itself: size, form, shape, margins, and the areas that follow.

use crate::units::{Hmm, MediaError, MediaName};
use crate::Switches;

/// How long one piece is, along the feed direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaLength {
    /// A sheet or a die-cut piece.
    Fixed(Hmm),
    /// A roll: any length from `min` to `max` can be cut.
    Continuous {
        /// Shortest piece the device can produce.
        min: Hmm,
        /// Longest piece the device can produce.
        max: Hmm,
    },
}

/// How the medium is supplied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaForm {
    /// Separate sheets.
    Sheet,
    /// A roll without marks or gaps.
    ContinuousRoll,
    /// A roll of pre-cut pieces.
    DieCutRoll {
        /// Space between two pieces.
        gap: Hmm,
    },
    /// A roll with printed black marks.
    MarkedRoll,
    /// Folded, perforated stock.
    FanFold,
}

/// The outline of one piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MediaShape {
    /// The whole bounding box.
    Rectangle,
    /// Corners rounded with this radius.
    RoundedRectangle {
        /// Corner radius.
        radius: Hmm,
    },
    /// An ellipse; a circle when width equals length.
    Ellipse,
    /// Any other die-cut outline. Its bounding box is the media size and the
    /// caller states the rectangle that is certainly inside it.
    Outline {
        /// Relative to the bounding box's top left corner.
        safe: RectHmm,
    },
}

/// A rectangle relative to the medium's top left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RectHmm {
    /// Distance from the left edge.
    pub x: Hmm,
    /// Distance from the leading edge.
    pub y: Hmm,
    /// Size across the head.
    pub width: Hmm,
    /// Size along the feed.
    pub height: Hmm,
}

impl RectHmm {
    /// The part both rectangles cover. When they do not overlap the result has
    /// zero size and still lies inside `self`.
    fn intersect(self, other: RectHmm) -> RectHmm {
        // One axis at a time, in u64 so that the ends cannot overflow.
        let axis = |a: u32, al: u32, b: u32, bl: u32| {
            let a_end = u64::from(a) + u64::from(al);
            let b_end = u64::from(b) + u64::from(bl);
            let start = u64::from(a.max(b)).min(a_end);
            let len = a_end.min(b_end).saturating_sub(start);
            // Both are at most `a + al`, which is inside the bounding box.
            (Hmm(start as u32), Hmm(len as u32))
        };
        let (x, width) = axis(self.x.0, self.width.0, other.x.0, other.width.0);
        let (y, height) = axis(self.y.0, self.height.0, other.y.0, other.height.0);
        RectHmm {
            x,
            y,
            width,
            height,
        }
    }
}

/// The edges the hardware cannot print on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Margins {
    /// Leading edge.
    pub top: Hmm,
    /// Right edge.
    pub right: Hmm,
    /// Trailing edge.
    pub bottom: Hmm,
    /// Left edge.
    pub left: Hmm,
}

/// What the device can put on this medium.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Colorants {
    /// One black.
    Black,
    /// Black and red.
    BlackRed,
    /// Shades of grey.
    Gray,
    /// Cyan, magenta, yellow.
    Cmy,
    /// Cyan, magenta, yellow, black.
    Cmyk,
    /// The device takes RGB and separates the colours itself.
    Rgb,
}

/// Which way the content is turned on the medium (IPP
/// `orientation-requested` 3, 4, 5, 6). Media dimensions stay as loaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// 0 degrees.
    #[default]
    Portrait,
    /// 90 degrees counter-clockwise.
    Landscape,
    /// 180 degrees.
    ReversePortrait,
    /// 90 degrees clockwise.
    ReverseLandscape,
}

impl Orientation {
    /// Does the content's width run along the feed direction?
    pub fn swaps_axes(self) -> bool {
        matches!(self, Orientation::Landscape | Orientation::ReverseLandscape)
    }
}

/// One side or both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sides {
    /// Front only.
    #[default]
    One,
    /// Both, flipped on the long edge.
    TwoLongEdge,
    /// Both, flipped on the short edge.
    TwoShortEdge,
}

/// One kind of medium.
///
/// The fields are public because drivers build tables of these; call
/// [`Media::validate`] on anything that came from outside.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Media {
    /// Across the head.
    pub width: Hmm,
    /// Along the feed direction.
    pub length: MediaLength,
    /// How it is supplied.
    pub form: MediaForm,
    /// Outline of one piece.
    pub shape: MediaShape,
    /// Hardware minimum margins.
    pub margins: Margins,
    /// Colours.
    pub colorants: Colorants,
    /// PWG self-describing name when one exists.
    pub name: Option<MediaName>,
}

/// The share of a corner radius that must be left free: `1 - 1/sqrt 2`, in
/// ten-thousandths, rounded up.
const CORNER: u64 = 2929;
/// The side of the largest rectangle inscribed in an ellipse, as a share of the
/// axis: `1/sqrt 2` in ten-thousandths, rounded down.
const INSCRIBED: u64 = 7071;

impl Media {
    /// Checks every rule of the specification.
    pub fn validate(&self) -> Result<(), MediaError> {
        self.validate_with(Switches::SOUND)
    }

    pub(crate) fn validate_with(&self, s: Switches) -> Result<(), MediaError> {
        let size = |h: Hmm| match h {
            Hmm(0) => Err(MediaError::ZeroSize),
            h if h > Hmm::MAX => Err(MediaError::TooLarge),
            _ => Ok(()),
        };
        // Margins must leave something: "a + b < size", summed in u64.
        let fits = |a: Hmm, b: Hmm, size: Hmm| {
            let sum = u64::from(a.0) + u64::from(b.0);
            let limit = u64::from(size.0) + u64::from(s.margins_may_fill);
            if sum < limit {
                Ok(())
            } else {
                Err(MediaError::MarginsExceedSize)
            }
        };
        size(self.width)?;
        let length = match self.length {
            MediaLength::Fixed(length) => {
                size(length)?;
                length
            }
            MediaLength::Continuous { min, max } => {
                size(max)?;
                if min > max {
                    return Err(MediaError::BadLengthRange);
                }
                size(min)?;
                if !matches!(self.form, MediaForm::ContinuousRoll | MediaForm::MarkedRoll)
                    || self.shape != MediaShape::Rectangle
                {
                    return Err(MediaError::FormMismatch);
                }
                max
            }
        };
        // The shortest piece the device may cut must still have something
        // left between its margins, or a job could ask for an impossible one.
        let shortest = match self.length {
            MediaLength::Fixed(length) => length,
            MediaLength::Continuous { min, .. } => min,
        };
        fits(self.margins.left, self.margins.right, self.width)?;
        fits(self.margins.top, self.margins.bottom, shortest)?;
        if let MediaForm::DieCutRoll { gap } = self.form {
            if gap == Hmm(0) {
                return Err(MediaError::BadGap);
            }
            if gap > Hmm::MAX {
                return Err(MediaError::TooLarge);
            }
        }
        match self.shape {
            MediaShape::Rectangle | MediaShape::Ellipse => {}
            MediaShape::RoundedRectangle { radius } => {
                if u64::from(radius.0) * 2 > u64::from(self.width.0.min(length.0)) {
                    return Err(MediaError::BadRadius);
                }
            }
            MediaShape::Outline { safe } => {
                let inside = |at: Hmm, len: Hmm, size: Hmm| {
                    len.0 > 0 && u64::from(at.0) + u64::from(len.0) <= u64::from(size.0)
                };
                if !inside(safe.x, safe.width, self.width) || !inside(safe.y, safe.height, length) {
                    return Err(MediaError::BadSafeArea);
                }
            }
        }
        Ok(())
    }

    /// The fixed length, or the longest piece of a roll.
    fn longest(&self) -> Hmm {
        match self.length {
            MediaLength::Fixed(length) => length,
            MediaLength::Continuous { max, .. } => max,
        }
    }

    /// The bounding box less the margins.
    pub fn printable(&self) -> Result<RectHmm, MediaError> {
        self.validate()?;
        let m = self.margins;
        // Validation proved both sums are below the sizes.
        Ok(RectHmm {
            x: m.left,
            y: m.top,
            width: Hmm(self.width.0 - m.left.0 - m.right.0),
            height: Hmm(self.longest().0 - m.top.0 - m.bottom.0),
        })
    }

    /// The printable area cut down to the rectangle that is certainly on the
    /// piece, given its shape. Rounding is always inward.
    pub fn safe_area(&self) -> Result<RectHmm, MediaError> {
        self.safe_area_with(Switches::SOUND)
    }

    pub(crate) fn safe_area_with(&self, s: Switches) -> Result<RectHmm, MediaError> {
        let printable = self.printable()?;
        let (width, height) = (self.width.0, self.longest().0);
        let inscribed = match self.shape {
            MediaShape::Rectangle => return Ok(printable),
            MediaShape::RoundedRectangle { radius } => {
                let exact = u64::from(radius.0) * CORNER;
                let inset = if s.round_outward {
                    exact / 10_000
                } else {
                    exact.div_ceil(10_000)
                } as u32;
                // radius <= half of each side, so twice the inset fits.
                let far = if s.inset_one_side { 0 } else { inset };
                RectHmm {
                    x: Hmm(inset),
                    y: Hmm(inset),
                    width: Hmm(width - inset - far),
                    height: Hmm(height - inset - far),
                }
            }
            MediaShape::Ellipse => {
                // The largest inscribed side, then one less if the leftover
                // would not split evenly: an off-centre rectangle of the full
                // side could put a corner just outside the ellipse.
                let side = |axis: u32| {
                    let mut kept = (u64::from(axis) * INSCRIBED / 10_000) as u32;
                    if s.round_outward {
                        kept = (u64::from(axis) * INSCRIBED).div_ceil(10_000) as u32 + 1;
                    } else if (axis - kept) % 2 == 1 {
                        kept = kept.saturating_sub(1);
                    }
                    let kept = kept.min(axis);
                    ((axis - kept) / 2, kept)
                };
                let (x, w) = side(width);
                let (y, h) = side(height);
                RectHmm {
                    x: Hmm(x),
                    y: Hmm(y),
                    width: Hmm(if s.inset_one_side { width - x } else { w }),
                    height: Hmm(h),
                }
            }
            MediaShape::Outline { safe } => safe,
        };
        Ok(printable.intersect(inscribed))
    }
}
