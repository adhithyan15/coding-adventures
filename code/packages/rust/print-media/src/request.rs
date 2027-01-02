//! What a job asks for, and what a driver says a medium means on its head.

use crate::media::{Media, MediaLength};
use crate::units::{Hmm, MediaError, MediaName};
use crate::Switches;

/// Devices report widths in whole millimetres, so sizes within 1 mm agree.
const TOLERANCE: u32 = 100;

/// Which medium a job wants.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MediaRequest {
    /// Whatever is in the device.
    Loaded,
    /// The medium with exactly this name.
    Named(MediaName),
    /// A size; `length: None` means a continuous roll.
    Size {
        /// Across the head.
        width: Hmm,
        /// Along the feed.
        length: Option<Hmm>,
    },
    /// Every field equal.
    Exact(Media),
}

impl MediaRequest {
    /// Does `media` satisfy this request?
    pub fn matches(&self, media: &Media) -> bool {
        self.matches_with(media, Switches::SOUND)
    }

    pub(crate) fn matches_with(&self, media: &Media, s: Switches) -> bool {
        match self {
            MediaRequest::Loaded => true,
            MediaRequest::Named(name) => media.name.as_ref() == Some(name),
            MediaRequest::Exact(want) => want == media,
            MediaRequest::Size { width, length } => {
                let close = |a: Hmm, b: Hmm| a.0.abs_diff(b.0) <= TOLERANCE;
                close(*width, media.width)
                    && match (*length, media.length) {
                        (None, MediaLength::Continuous { .. }) => true,
                        (None, MediaLength::Fixed(_)) => false,
                        (Some(want), MediaLength::Fixed(have)) => {
                            if s.tolerance_width_only {
                                want == Hmm(have.0 / 100 * 100)
                            } else {
                                close(want, have)
                            }
                        }
                        (Some(want), MediaLength::Continuous { min, max }) => {
                            min <= want && want <= max
                        }
                    }
            }
        }
    }
}

/// What a driver says a given medium means on its own head.
///
/// These numbers come from the driver's tables, not from [`Media::margins`]:
/// pixel pitch and head offsets are facts about the device.
///
/// The fields are public plain data, so nothing stops an impossible value.
/// **Whoever constructs one, a driver's table or a hand-written value, must
/// call [`ResolvedMedia::validate`] before using or passing it on**, and whoever
/// receives one from code it does not trust must call it again. This crate
/// constructs none itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResolvedMedia {
    /// The medium described.
    pub media: Media,
    /// Dots per inch across the head.
    pub dpi_x: u16,
    /// Dots per inch along the feed.
    pub dpi_y: u16,
    /// Dots that can be marked across the head.
    pub printable_width_px: u32,
    /// Dots along the feed; `None` for continuous media.
    pub printable_height_px: Option<u32>,
    /// Shortest piece, in dots. Equal to `max_length_px` for fixed media.
    pub min_length_px: u32,
    /// Longest piece, in dots.
    pub max_length_px: u32,
    /// Printable top left relative to the medium's, across.
    pub offset_x_px: u32,
    /// Printable top left relative to the medium's, along.
    pub offset_y_px: u32,
}

impl ResolvedMedia {
    /// Checks that the dot geometry lies on the medium it describes.
    ///
    /// ```text
    ///   across:  offset_x + printable_width  <= width  in dots at dpi_x
    ///   fixed:   offset_y + printable_height <= length in dots at dpi_y,
    ///            min_length = max_length <= length in dots,
    ///            offset_y + printable_height <= max_length
    ///   roll:    length min in dots <= min_length <= max_length
    ///            <= length max in dots,  offset_y < max_length
    /// ```
    ///
    /// Sums are in `u64`. Anything not shown to fit is refused.
    pub fn validate(&self) -> Result<(), MediaError> {
        let across = self.media.width.to_px(self.dpi_x)?;
        let along = |length: Hmm| length.to_px(self.dpi_y);
        // Refuses a zero `dpi_y` even before the medium is looked at.
        along(Hmm(0))?;
        self.media.validate()?;
        if self.min_length_px > self.max_length_px {
            return Err(MediaError::BadLengthRange);
        }
        if self.printable_width_px == 0 || self.min_length_px == 0 {
            return Err(MediaError::ZeroSize);
        }
        let fits = |offset: u32, size: u32, limit: u32| {
            if u64::from(offset) + u64::from(size) <= u64::from(limit) {
                Ok(())
            } else {
                Err(MediaError::OutsideMedium)
            }
        };
        fits(self.offset_x_px, self.printable_width_px, across)?;
        match (self.media.length, self.printable_height_px) {
            (MediaLength::Fixed(length), Some(height)) => {
                if height == 0 {
                    return Err(MediaError::ZeroSize);
                }
                if self.min_length_px != self.max_length_px {
                    return Err(MediaError::BadLengthRange);
                }
                let length = along(length)?;
                fits(0, self.max_length_px, length)?;
                // The rows must be on the piece as the medium has it and as
                // this value states it.
                fits(self.offset_y_px, height, length)?;
                fits(self.offset_y_px, height, self.max_length_px)
            }
            (MediaLength::Continuous { min, max }, None) => {
                if self.min_length_px < along(min)? {
                    return Err(MediaError::OutsideMedium);
                }
                fits(0, self.max_length_px, along(max)?)?;
                // At least one line of the longest piece is past the offset.
                fits(self.offset_y_px, 1, self.max_length_px)
            }
            // A height on a roll, or none on a piece of fixed length.
            _ => Err(MediaError::FormMismatch),
        }
    }
}
