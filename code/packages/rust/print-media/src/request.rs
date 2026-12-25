//! What a job asks for, and what a driver says a medium means on its head.

use crate::media::{Media, MediaLength};
use crate::units::{Hmm, MediaName};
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
