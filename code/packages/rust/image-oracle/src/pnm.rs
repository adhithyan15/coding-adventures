//! A bounded reader of the Netpbm formats the reference tools write: PPM
//! (`P6`) and PGM (`P5`) with maxval 255, PBM (`P4`), and PAM (`P7`) as RGB or
//! grey with alpha at any maxval.
//!
//! ```text
//! P6 <ws> width <ws> height <ws> 255 <one ws byte> width*height*3 bytes
//! ```
//!
//! `#` comments are allowed between header tokens. The raster must be exactly
//! as long as the header says: a short one is a cut reference, a long one is
//! something we do not understand, and neither may become the expected answer.

use pixel_container::PixelContainer;

/// Why a PNM file was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PnmError {
    /// Not `P4`, `P5`, `P6` or `P7`.
    Magic,
    /// A header number is missing, not decimal, or over ten digits.
    Header,
    /// Maxval is not 255.
    Maxval,
    /// A side is zero or `width * height` is over the limit.
    Size,
    /// The raster is not the length the header promises.
    Length,
    /// The pixel buffer could not be allocated.
    Memory,
}

/// Parses a Netpbm file of at most `max_pixels` pixels into RGBA.
pub fn parse(bytes: &[u8], max_pixels: u64) -> Result<PixelContainer, PnmError> {
    let channels: usize = match bytes.get(..2) {
        Some(b"P4") => return bitmap(bytes, max_pixels),
        Some(b"P7") => return arbitrary(bytes, max_pixels),
        Some(b"P6") => 3,
        Some(b"P5") => 1,
        _ => return Err(PnmError::Magic),
    };
    let mut at = 2;
    let width = number(bytes, &mut at)?;
    let height = number(bytes, &mut at)?;
    if number(bytes, &mut at)? != 255 {
        return Err(PnmError::Maxval);
    }
    if !bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        return Err(PnmError::Header);
    }
    at = at.saturating_add(1);
    let raster = bytes.get(at..).unwrap_or_default();
    from_raster(width, height, channels, raster, max_pixels)
}

/// Builds RGBA from a headerless raster of 1 (grey), 3 (RGB) or 4 (RGBA)
/// channels per pixel.
pub fn from_raster(
    width: u32,
    height: u32,
    channels: usize,
    raster: &[u8],
    max_pixels: u64,
) -> Result<PixelContainer, PnmError> {
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels == 0 || pixels > max_pixels {
        return Err(PnmError::Size);
    }
    let pixels = usize::try_from(pixels).map_err(|_| PnmError::Size)?;
    if channels == 0 || pixels.checked_mul(channels) != Some(raster.len()) {
        return Err(PnmError::Length);
    }
    let bytes = pixels.checked_mul(4).ok_or(PnmError::Size)?;
    let mut data = Vec::new();
    data.try_reserve_exact(bytes)
        .map_err(|_| PnmError::Memory)?;
    for pixel in raster.chunks_exact(channels) {
        match *pixel {
            [r, g, b, a] => data.extend([r, g, b, a]),
            [r, g, b] => data.extend([r, g, b, 255]),
            [grey] => data.extend([grey, grey, grey, 255]),
            _ => return Err(PnmError::Length),
        }
    }
    Ok(PixelContainer {
        width,
        height,
        data,
    })
}

/// PBM (`P4`): one bit a pixel, rows padded to a byte, a set bit is black.
/// `giftopnm` writes black-and-white pictures and every transparency mask
/// this way.
fn bitmap(bytes: &[u8], max_pixels: u64) -> Result<PixelContainer, PnmError> {
    let mut at = 2;
    let width = number(bytes, &mut at)?;
    let height = number(bytes, &mut at)?;
    if !bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        return Err(PnmError::Header);
    }
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels == 0 || pixels > max_pixels {
        return Err(PnmError::Size);
    }
    let raster = bytes.get(at.saturating_add(1)..).unwrap_or_default();
    let stride = usize::try_from(width.div_ceil(8)).map_err(|_| PnmError::Size)?;
    let rows = usize::try_from(height).map_err(|_| PnmError::Size)?;
    if stride.checked_mul(rows) != Some(raster.len()) {
        return Err(PnmError::Length);
    }
    let size = usize::try_from(pixels).ok().and_then(|p| p.checked_mul(4));
    let mut data = Vec::new();
    data.try_reserve_exact(size.ok_or(PnmError::Size)?)
        .map_err(|_| PnmError::Memory)?;
    let width_usize = usize::try_from(width).map_err(|_| PnmError::Size)?;
    for row in raster.chunks_exact(stride) {
        let bits = row
            .iter()
            .flat_map(|&byte| (0..8u32).map(move |i| byte & (0x80 >> i)));
        for bit in bits.take(width_usize) {
            let value = if bit == 0 { 255 } else { 0 };
            data.extend([value, value, value, 255]);
        }
    }
    Ok(PixelContainer {
        width,
        height,
        data,
    })
}

/// PAM (`P7`): RGB or grey, each with alpha, header lines in the usual order.
/// Committed references for transparent pictures and `pngtopam -alphapam` use
/// it. Samples are scaled to eight bits, rounding to nearest, because a PNG of
/// one or sixteen bits keeps its own maxval here:
///
/// ```text
/// out = (sample * 255 + maxval / 2) / maxval      maxval 1:     0, 255
///                                                 maxval 65535: 0x8080 -> 128
/// ```
fn arbitrary(bytes: &[u8], max_pixels: u64) -> Result<PixelContainer, PnmError> {
    let mut at = 2;
    keyword(bytes, &mut at, b"WIDTH")?;
    let width = number(bytes, &mut at)?;
    keyword(bytes, &mut at, b"HEIGHT")?;
    let height = number(bytes, &mut at)?;
    keyword(bytes, &mut at, b"DEPTH")?;
    let depth = number(bytes, &mut at)?;
    keyword(bytes, &mut at, b"MAXVAL")?;
    let maxval = number(bytes, &mut at)?;
    if !(1..=65_535).contains(&maxval) {
        return Err(PnmError::Maxval);
    }
    let (kind, channels): (&[u8], usize) = match depth {
        2 => (b"TUPLTYPE GRAYSCALE_ALPHA", 2),
        4 => (b"TUPLTYPE RGB_ALPHA", 4),
        _ => return Err(PnmError::Header),
    };
    keyword(bytes, &mut at, kind)?;
    keyword(bytes, &mut at, b"ENDHDR")?;
    if bytes.get(at) != Some(&b'\n') {
        return Err(PnmError::Header);
    }
    at = at.saturating_add(1);
    let raster = bytes.get(at..).unwrap_or_default();

    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels == 0 || pixels > max_pixels {
        return Err(PnmError::Size);
    }
    let size = if maxval > 255 { 2usize } else { 1 };
    let pixel = channels.checked_mul(size).ok_or(PnmError::Size)?;
    let pixels = usize::try_from(pixels).map_err(|_| PnmError::Size)?;
    if pixels.checked_mul(pixel) != Some(raster.len()) {
        return Err(PnmError::Length);
    }
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(pixels.checked_mul(channels).ok_or(PnmError::Size)?)
        .map_err(|_| PnmError::Memory)?;
    for sample in raster.chunks_exact(size) {
        let value = match *sample {
            [byte] => u32::from(byte),
            [high, low] => u32::from(u16::from_be_bytes([high, low])),
            _ => return Err(PnmError::Length),
        };
        if value > maxval {
            return Err(PnmError::Maxval);
        }
        let scaled = value
            .saturating_mul(255)
            .saturating_add(maxval >> 1)
            .checked_div(maxval)
            .and_then(|v| u8::try_from(v).ok());
        samples.push(scaled.ok_or(PnmError::Maxval)?);
    }
    if channels == 2 {
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(pixels.checked_mul(4).ok_or(PnmError::Size)?)
            .map_err(|_| PnmError::Memory)?;
        let (pairs, _) = samples.as_chunks::<2>();
        for &[grey, alpha] in pairs {
            rgba.extend([grey, grey, grey, alpha]);
        }
        samples = rgba;
    }
    Ok(PixelContainer {
        width,
        height,
        data: samples,
    })
}

/// Reads one decimal header token after optional whitespace and comments.
/// Consume `key` at the start of the next line.
fn keyword(bytes: &[u8], at: &mut usize, key: &[u8]) -> Result<(), PnmError> {
    let rest = bytes.get(*at..).and_then(|r| r.strip_prefix(b"\n"));
    if !rest.is_some_and(|r| r.starts_with(key)) {
        return Err(PnmError::Header);
    }
    *at = at.saturating_add(1).saturating_add(key.len());
    Ok(())
}

fn number(bytes: &[u8], at: &mut usize) -> Result<u32, PnmError> {
    let mut separated = false;
    loop {
        match bytes.get(*at) {
            Some(b) if b.is_ascii_whitespace() => {
                separated = true;
                *at = at.saturating_add(1);
            }
            Some(b'#') => {
                while bytes.get(*at).is_some_and(|&b| b != b'\n') {
                    *at = at.saturating_add(1);
                }
            }
            _ => break,
        }
    }
    let start = *at;
    let mut value: u32 = 0;
    while let Some(digit) = bytes.get(*at).filter(|b| b.is_ascii_digit()) {
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(u32::from(digit.saturating_sub(b'0'))))
            .ok_or(PnmError::Header)?;
        *at = at.saturating_add(1);
        if at.saturating_sub(start) > 10 {
            return Err(PnmError::Header);
        }
    }
    if separated && *at > start {
        Ok(value)
    } else {
        Err(PnmError::Header)
    }
}
