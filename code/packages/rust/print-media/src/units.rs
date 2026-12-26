//! Lengths, names and errors.

use alloc::string::String;

use crate::Switches;

/// A length in hundredths of a millimetre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hmm(pub u32);

impl Hmm {
    /// Hundredths of a millimetre in an inch (25.4 mm, exactly).
    pub const PER_INCH: u32 = 2540;
    /// 100 m: the longest length any medium may state.
    pub const MAX: Hmm = Hmm(10_000_000);

    /// The number of device dots this length covers at `dpi`, rounded half up.
    /// A `dpi` of 0 is [`MediaError::ZeroDpi`], as in [`Hmm::from_px`].
    ///
    /// ```text
    ///   px = floor((h * dpi + 1270) / 2540)
    /// ```
    ///
    /// Computed in `u64`, so it cannot overflow on the way; a result too large
    /// for `u32` (only possible for lengths far beyond [`Hmm::MAX`]) is
    /// `u32::MAX`.
    ///
    /// The result is a dot count, not a safe allocation size: a width times a
    /// height in dots can pass `usize` and any sensible memory budget. Size
    /// buffers with `checked_mul` and refuse anything above your own cap.
    pub fn to_px(self, dpi: u16) -> Result<u32, MediaError> {
        self.to_px_with(dpi, Switches::SOUND)
    }

    pub(crate) fn to_px_with(self, dpi: u16, s: Switches) -> Result<u32, MediaError> {
        if dpi == 0 {
            return Err(MediaError::ZeroDpi);
        }
        let half = if s.truncate_px {
            0
        } else {
            u64::from(Self::PER_INCH / 2)
        };
        let px = (u64::from(self.0) * u64::from(dpi) + half) / u64::from(Self::PER_INCH);
        Ok(u32::try_from(px).unwrap_or(u32::MAX))
    }

    /// The length of `px` dots at `dpi`, rounded half up. Refuses a `dpi` of 0
    /// and a length above [`Hmm::MAX`]. As with [`Hmm::to_px`], multiply dot
    /// counts with `checked_mul` and your own cap before allocating.
    pub fn from_px(px: u32, dpi: u16) -> Result<Hmm, MediaError> {
        Self::from_px_with(px, dpi, Switches::SOUND)
    }

    pub(crate) fn from_px_with(px: u32, dpi: u16, s: Switches) -> Result<Hmm, MediaError> {
        if dpi == 0 {
            return Err(MediaError::ZeroDpi);
        }
        let inch = if s.short_inch {
            254
        } else {
            u64::from(Self::PER_INCH)
        };
        let hmm = (u64::from(px) * inch + u64::from(dpi / 2)) / u64::from(dpi);
        Hmm::bounded(hmm)
    }

    /// `value` as a length, if it is at most [`Hmm::MAX`].
    pub(crate) fn bounded(value: u64) -> Result<Hmm, MediaError> {
        match u32::try_from(value) {
            Ok(v) if v <= Self::MAX.0 => Ok(Hmm(v)),
            _ => Err(MediaError::TooLarge),
        }
    }
}

/// Why a medium, name or conversion was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaError {
    /// A resolution of 0 dots per inch.
    ZeroDpi,
    /// A width or length of 0.
    ZeroSize,
    /// A length above [`Hmm::MAX`].
    TooLarge,
    /// The margins leave nothing to print on.
    MarginsExceedSize,
    /// A continuous range with `min > max`.
    BadLengthRange,
    /// A corner radius above half the shorter side.
    BadRadius,
    /// A die-cut gap of 0.
    BadGap,
    /// An outline's safe rectangle that is empty or outside the label.
    BadSafeArea,
    /// A form, length and shape that do not go together.
    FormMismatch,
    /// A name that is not 1..=64 bytes of `a-z 0-9 . _ -`, or begins with `.` or `-`.
    BadName,
    /// Not a `class_name_WxHunit` name.
    BadPwgName,
    /// A resolved geometry whose dots do not lie on the medium.
    OutsideMedium,
}

impl core::fmt::Display for MediaError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            MediaError::ZeroDpi => "zero dots per inch",
            MediaError::ZeroSize => "zero size",
            MediaError::TooLarge => "length above 100 m",
            MediaError::MarginsExceedSize => "margins leave nothing to print on",
            MediaError::BadLengthRange => "minimum length above maximum",
            MediaError::BadRadius => "corner radius above half the shorter side",
            MediaError::BadGap => "zero gap between die-cut pieces",
            MediaError::BadSafeArea => "safe area empty or outside the label",
            MediaError::FormMismatch => "form, length and shape do not go together",
            MediaError::BadName => "bad media name",
            MediaError::BadPwgName => "not a PWG self-describing size name",
            MediaError::OutsideMedium => "resolved dots do not lie on the medium",
        })
    }
}

impl core::error::Error for MediaError {}

/// A media name: 1 to 64 bytes of `a-z`, `0-9`, `.`, `_` and `-`, not
/// beginning with `.` or `-`.
///
/// So a name has no spaces, quotes, separators or control bytes, and is never
/// `.`, `..` or an option-like `-x`. That is all that is promised: it is not a
/// check that a name is safe as a path component on every file system or as an
/// argument to every program.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MediaName(String);

impl MediaName {
    /// Checks and copies `name`.
    pub fn new(name: &str) -> Result<Self, MediaError> {
        let ok = |b: u8| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-');
        if name.is_empty()
            || name.len() > 64
            || name.starts_with(['.', '-'])
            || !name.bytes().all(ok)
        {
            return Err(MediaError::BadName);
        }
        Ok(MediaName(String::from(name)))
    }

    /// The text of the name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
