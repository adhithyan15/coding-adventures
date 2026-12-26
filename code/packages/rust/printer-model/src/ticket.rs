//! The job ticket: how to print, never what, and never when.
//!
//! ## Wire form, version 1 (all integers little-endian)
//!
//! ```text
//!   u8 version = 1
//!   media request: u8 tag (0 loaded, 1 named, 2 size, 3 exact) and its fields
//!   u8 orientation | u8 sides | u16 copies | u8 colour | u8 quality
//!   u8 cut | u8 staple | u8 punch
//!   u8 count, then per vendor option: u8 key length, key, u8 value length, value
//! ```
//!
//! The form is **canonical**: each ticket has exactly one encoding (vendor keys
//! ascend strictly, flags are 0 or 1, nothing follows the last field). That is
//! what lets a queue fingerprint the bytes: the same request gives the same
//! digest.
//!
//! The decoder reads stored, possibly damaged bytes. It checks every length
//! against what is left before using it and allocates only for names and vendor
//! options it has already seen.

use alloc::string::String;
use alloc::vec::Vec;

use print_media::{
    Colorants, Hmm, Margins, Media, MediaError, MediaForm, MediaLength, MediaName, MediaRequest,
    MediaShape, Orientation, RectHmm, Sides,
};

use crate::Switches;

const VERSION: u8 = 1;
/// The most copies one ticket may ask for.
pub const MAX_COPIES: u16 = 999;
/// The most vendor options.
pub const MAX_VENDOR_OPTIONS: usize = 16;
/// The longest vendor key, in ASCII bytes.
pub const MAX_VENDOR_KEY: usize = 32;
/// The longest vendor value.
pub const MAX_VENDOR_VALUE: usize = 128;

/// Colour wanted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorMode {
    /// Whatever the content and device suggest.
    #[default]
    Auto,
    /// One colour.
    Monochrome,
    /// Two colours.
    BlackRed,
    /// Full colour.
    Color,
}

/// Quality wanted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Fast.
    Draft,
    /// Normal.
    #[default]
    Standard,
    /// Best.
    High,
}

/// Where to cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CutChoice {
    /// After every page.
    #[default]
    EachPage,
    /// Once, after the job.
    EndOfJob,
    /// Not at all.
    None,
}

/// What happens to the paper after printing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Finishing {
    /// Cutting.
    pub cut: CutChoice,
    /// Stapling.
    pub staple: bool,
    /// Hole punching.
    pub punch: bool,
}

/// Why a ticket was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketError {
    /// `copies` is 0 or above [`MAX_COPIES`].
    Copies,
    /// The requested medium breaks a rule.
    Media(MediaError),
    /// More than [`MAX_VENDOR_OPTIONS`] options.
    TooManyOptions,
    /// A vendor key or value is empty, too long or not ASCII, or a key repeats.
    BadOption,
    /// A shape this version cannot write down.
    UnknownShape,
    /// A version byte this build does not know.
    Version,
    /// The bytes end in the middle of a field.
    Truncated,
    /// Bytes follow the last field.
    TrailingBytes,
    /// A tag or flag with no meaning, or options out of order.
    Invalid,
}

/// Dialect-specific settings, kept sorted by key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VendorOptions(Vec<(String, Vec<u8>)>);

impl VendorOptions {
    /// Adds one setting. The key is 1..=32 printable ASCII bytes and new; the
    /// value is at most 128 bytes.
    pub fn insert(&mut self, key: &str, value: &[u8]) -> Result<(), TicketError> {
        let ascii = key.bytes().all(|b| (0x21..=0x7E).contains(&b));
        if key.is_empty() || key.len() > MAX_VENDOR_KEY || !ascii || value.len() > MAX_VENDOR_VALUE
        {
            return Err(TicketError::BadOption);
        }
        let Err(at) = self.0.binary_search_by(|(k, _)| k.as_str().cmp(key)) else {
            return Err(TicketError::BadOption);
        };
        if self.0.len() >= MAX_VENDOR_OPTIONS {
            return Err(TicketError::TooManyOptions);
        }
        self.0.insert(at, (String::from(key), value.to_vec()));
        Ok(())
    }

    /// The settings, ordered by key.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[u8])> + '_ {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_slice()))
    }
}

/// How a job should be printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobTicket {
    /// On what.
    pub media: MediaRequest,
    /// Which way up.
    pub orientation: Orientation,
    /// One side or two.
    pub sides: Sides,
    /// 1 to [`MAX_COPIES`].
    pub copies: u16,
    /// Colour.
    pub color: ColorMode,
    /// Quality.
    pub quality: Quality,
    /// Finishing.
    pub finishing: Finishing,
    /// Dialect settings.
    pub vendor: VendorOptions,
}

impl Default for JobTicket {
    /// One plain copy on whatever is loaded.
    fn default() -> Self {
        JobTicket {
            media: MediaRequest::Loaded,
            orientation: Orientation::Portrait,
            sides: Sides::One,
            copies: 1,
            color: ColorMode::Auto,
            quality: Quality::Standard,
            finishing: Finishing::default(),
            vendor: VendorOptions::default(),
        }
    }
}

impl JobTicket {
    /// Checks the numbers. Call it before [`JobTicket::encode`].
    pub fn validate(&self) -> Result<(), TicketError> {
        if !(1..=MAX_COPIES).contains(&self.copies) {
            return Err(TicketError::Copies);
        }
        if let MediaRequest::Exact(media) = &self.media {
            media.validate().map_err(TicketError::Media)?;
            if shape_tag(&media.shape).is_none() {
                return Err(TicketError::UnknownShape);
            }
        }
        Ok(())
    }

    /// Appends the canonical bytes to `out`. A ticket that does not pass
    /// [`JobTicket::validate`] produces bytes that `decode` refuses.
    pub fn encode(&self, out: &mut Vec<u8>) {
        self.encode_with(out, Switches::SOUND);
    }

    pub(crate) fn encode_with(&self, out: &mut Vec<u8>, s: Switches) {
        out.push(VERSION);
        put_request(out, &self.media);
        let orientation = match self.orientation {
            Orientation::Portrait => 0,
            Orientation::Landscape => 1,
            Orientation::ReversePortrait => 2,
            Orientation::ReverseLandscape => 3,
        };
        let sides = match self.sides {
            Sides::One => 0,
            Sides::TwoLongEdge => 1,
            Sides::TwoShortEdge => 2,
        };
        if s.swap_sides_orientation {
            out.extend_from_slice(&[sides, orientation]);
        } else {
            out.extend_from_slice(&[orientation, sides]);
        }
        out.extend_from_slice(&self.copies.to_le_bytes());
        out.push(match self.color {
            ColorMode::Auto => 0,
            ColorMode::Monochrome => 1,
            ColorMode::BlackRed => 2,
            ColorMode::Color => 3,
        });
        out.push(match self.quality {
            Quality::Draft => 0,
            Quality::Standard => 1,
            Quality::High => 2,
        });
        out.push(match self.finishing.cut {
            CutChoice::EachPage => 0,
            CutChoice::EndOfJob => 1,
            CutChoice::None => 2,
        });
        out.push(u8::from(self.finishing.staple));
        out.push(u8::from(self.finishing.punch));
        out.push(self.vendor.0.len() as u8);
        for (key, value) in self.vendor.iter() {
            out.push(key.len() as u8);
            out.extend_from_slice(key.as_bytes());
            out.push(value.len() as u8);
            out.extend_from_slice(value);
        }
    }

    /// Reads exactly one ticket.
    pub fn decode(bytes: &[u8]) -> Result<Self, TicketError> {
        Self::decode_with(bytes, Switches::SOUND)
    }

    pub(crate) fn decode_with(bytes: &[u8], s: Switches) -> Result<Self, TicketError> {
        let mut r = Reader(bytes);
        if r.u8()? != VERSION {
            return Err(TicketError::Version);
        }
        let media = take_request(&mut r)?;
        let orientation = match r.u8()? {
            0 => Orientation::Portrait,
            1 => Orientation::Landscape,
            2 => Orientation::ReversePortrait,
            3 => Orientation::ReverseLandscape,
            _ => return Err(TicketError::Invalid),
        };
        let sides = match r.u8()? {
            0 => Sides::One,
            1 => Sides::TwoLongEdge,
            2 => Sides::TwoShortEdge,
            _ => return Err(TicketError::Invalid),
        };
        let copies = r.u16()?;
        let color = match r.u8()? {
            0 => ColorMode::Auto,
            1 => ColorMode::Monochrome,
            2 => ColorMode::BlackRed,
            3 => ColorMode::Color,
            _ => return Err(TicketError::Invalid),
        };
        let quality = match r.u8()? {
            0 => Quality::Draft,
            1 => Quality::Standard,
            2 => Quality::High,
            _ => return Err(TicketError::Invalid),
        };
        let cut = match r.u8()? {
            0 => CutChoice::EachPage,
            1 => CutChoice::EndOfJob,
            2 => CutChoice::None,
            _ => return Err(TicketError::Invalid),
        };
        let finishing = Finishing {
            cut,
            staple: r.flag()?,
            punch: r.flag()?,
        };
        let count = usize::from(r.u8()?);
        let mut vendor = VendorOptions::default();
        if s.trust_length {
            vendor.0.reserve(count * 1024);
        }
        if count > MAX_VENDOR_OPTIONS {
            return Err(TicketError::TooManyOptions);
        }
        let mut previous: Option<&[u8]> = None;
        for _ in 0..count {
            let key = r.short_bytes()?;
            let value = r.short_bytes()?;
            if previous.is_some_and(|p| p >= key) {
                return Err(TicketError::Invalid);
            }
            previous = Some(key);
            let key = core::str::from_utf8(key).map_err(|_| TicketError::BadOption)?;
            vendor.insert(key, value)?;
        }
        if !r.0.is_empty() {
            return Err(TicketError::TrailingBytes);
        }
        let ticket = JobTicket {
            media,
            orientation,
            sides,
            copies,
            color,
            quality,
            finishing,
            vendor,
        };
        ticket.validate()?;
        Ok(ticket)
    }
}

/// The wire tag of a shape; `None` for a shape added after this version.
fn shape_tag(shape: &MediaShape) -> Option<u8> {
    match shape {
        MediaShape::Rectangle => Some(0),
        MediaShape::RoundedRectangle { .. } => Some(1),
        MediaShape::Ellipse => Some(2),
        MediaShape::Outline { .. } => Some(3),
        _ => None,
    }
}

fn put_u32(out: &mut Vec<u8>, v: Hmm) {
    out.extend_from_slice(&v.0.to_le_bytes());
}

fn put_name(out: &mut Vec<u8>, name: &MediaName) {
    out.push(name.as_str().len() as u8);
    out.extend_from_slice(name.as_str().as_bytes());
}

fn put_request(out: &mut Vec<u8>, request: &MediaRequest) {
    match request {
        MediaRequest::Loaded => out.push(0),
        MediaRequest::Named(name) => {
            out.push(1);
            put_name(out, name);
        }
        MediaRequest::Size { width, length } => {
            out.push(2);
            put_u32(out, *width);
            out.push(u8::from(length.is_some()));
            if let Some(length) = length {
                put_u32(out, *length);
            }
        }
        MediaRequest::Exact(media) => {
            out.push(3);
            put_media(out, media);
        }
    }
}

fn put_media(out: &mut Vec<u8>, m: &Media) {
    put_u32(out, m.width);
    match m.length {
        MediaLength::Fixed(length) => {
            out.push(0);
            put_u32(out, length);
        }
        MediaLength::Continuous { min, max } => {
            out.push(1);
            put_u32(out, min);
            put_u32(out, max);
        }
    }
    match m.form {
        MediaForm::Sheet => out.push(0),
        MediaForm::ContinuousRoll => out.push(1),
        MediaForm::DieCutRoll { gap } => {
            out.push(2);
            put_u32(out, gap);
        }
        MediaForm::MarkedRoll => out.push(3),
        MediaForm::FanFold => out.push(4),
    }
    out.push(shape_tag(&m.shape).unwrap_or(u8::MAX));
    match m.shape {
        MediaShape::RoundedRectangle { radius } => put_u32(out, radius),
        MediaShape::Outline { safe } => {
            for v in [safe.x, safe.y, safe.width, safe.height] {
                put_u32(out, v);
            }
        }
        _ => {}
    }
    let g = m.margins;
    for v in [g.top, g.right, g.bottom, g.left] {
        put_u32(out, v);
    }
    out.push(match m.colorants {
        Colorants::Black => 0,
        Colorants::BlackRed => 1,
        Colorants::Gray => 2,
        Colorants::Cmy => 3,
        Colorants::Cmyk => 4,
        Colorants::Rgb => 5,
    });
    out.push(u8::from(m.name.is_some()));
    if let Some(name) = &m.name {
        put_name(out, name);
    }
}

/// The unread bytes. Every read checks the length first.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], TicketError> {
        if n > self.0.len() {
            return Err(TicketError::Truncated);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, TicketError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, TicketError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn hmm(&mut self) -> Result<Hmm, TicketError> {
        let b = self.take(4)?;
        Ok(Hmm(u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
    }

    fn flag(&mut self) -> Result<bool, TicketError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(TicketError::Invalid),
        }
    }

    /// A `u8` length and that many bytes.
    fn short_bytes(&mut self) -> Result<&'a [u8], TicketError> {
        let n = self.u8()?;
        self.take(usize::from(n))
    }

    fn name(&mut self) -> Result<MediaName, TicketError> {
        let text = core::str::from_utf8(self.short_bytes()?).map_err(|_| TicketError::Invalid)?;
        MediaName::new(text).map_err(TicketError::Media)
    }
}

fn take_request(r: &mut Reader<'_>) -> Result<MediaRequest, TicketError> {
    Ok(match r.u8()? {
        0 => MediaRequest::Loaded,
        1 => MediaRequest::Named(r.name()?),
        2 => MediaRequest::Size {
            width: r.hmm()?,
            length: if r.flag()? { Some(r.hmm()?) } else { None },
        },
        3 => MediaRequest::Exact(take_media(r)?),
        _ => return Err(TicketError::Invalid),
    })
}

fn take_media(r: &mut Reader<'_>) -> Result<Media, TicketError> {
    let width = r.hmm()?;
    let length = match r.u8()? {
        0 => MediaLength::Fixed(r.hmm()?),
        1 => MediaLength::Continuous {
            min: r.hmm()?,
            max: r.hmm()?,
        },
        _ => return Err(TicketError::Invalid),
    };
    let form = match r.u8()? {
        0 => MediaForm::Sheet,
        1 => MediaForm::ContinuousRoll,
        2 => MediaForm::DieCutRoll { gap: r.hmm()? },
        3 => MediaForm::MarkedRoll,
        4 => MediaForm::FanFold,
        _ => return Err(TicketError::Invalid),
    };
    let shape = match r.u8()? {
        0 => MediaShape::Rectangle,
        1 => MediaShape::RoundedRectangle { radius: r.hmm()? },
        2 => MediaShape::Ellipse,
        3 => MediaShape::Outline {
            safe: RectHmm {
                x: r.hmm()?,
                y: r.hmm()?,
                width: r.hmm()?,
                height: r.hmm()?,
            },
        },
        _ => return Err(TicketError::Invalid),
    };
    let margins = Margins {
        top: r.hmm()?,
        right: r.hmm()?,
        bottom: r.hmm()?,
        left: r.hmm()?,
    };
    let colorants = match r.u8()? {
        0 => Colorants::Black,
        1 => Colorants::BlackRed,
        2 => Colorants::Gray,
        3 => Colorants::Cmy,
        4 => Colorants::Cmyk,
        5 => Colorants::Rgb,
        _ => return Err(TicketError::Invalid),
    };
    let name = if r.flag()? { Some(r.name()?) } else { None };
    Ok(Media {
        width,
        length,
        form,
        shape,
        margins,
        colorants,
        name,
    })
}
