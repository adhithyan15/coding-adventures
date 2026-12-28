//! The repository's decoders, seen as [`CodecUnderTest`].
//!
//! A decoder can answer a damaged file in two honest ways: refuse it, or
//! return the picture it could recover **and say so**. The oracle treats the
//! two alike and fails only a clean `Ok`, so an adapter that drops the flag
//! turns an honest decoder into a silent accepter.
//!
//! | decoder | damage it can report | what `damaged` is |
//! |---|---|---|
//! | `image-codec-jpeg` | `JpegWarnings`: `truncated`, `corrupt` | either one |
//! | `image-codec-gif` | none: it decodes or it refuses | `false` |
//! | `png` | none: it decodes or it refuses | `false` |
//!
//! JPEG and GIF are also given the adapter's own pixel limit. Without it they
//! would apply their default (4096 x 4096) and refuse a large photograph that
//! the caller had asked the gallery to take.

use gallery_corpus::Format;
use image_oracle::{CodecUnderTest, Decoded, Refusal};
use pixel_container::PixelContainer;

use crate::probe::declared_pixels;

/// The most pixels an adapter admits, whatever its caller asks for: 64 million,
/// enough for any camera photograph. A header is a few bytes and can claim 65535 x
/// 65535; a decoder told to allow that allocates 17 GiB and the process is
/// killed (CWE-789).
pub const MAX_ADAPTER_PIXELS: u64 = 1 << 26;

/// The caller's limit, never over [`MAX_ADAPTER_PIXELS`]. The one place that is
/// decided, for the header check and for the decoders alike.
fn held(max_pixels: u64) -> u64 {
    max_pixels.min(MAX_ADAPTER_PIXELS)
}

/// Refuses, before `decode` runs, a file that declares more than
/// `max_pixels`, as [`held`].
fn decode_with(
    format: Format,
    max_pixels: u64,
    bytes: &[u8],
    decode: impl FnOnce(&[u8]) -> Result<Decoded, String>,
) -> Result<Decoded, Refusal> {
    if declared_pixels(format, bytes) > held(max_pixels) {
        return Err(Refusal::new("declared size over the gallery limit"));
    }
    decode(bytes).map_err(|message| Refusal::new(&message))
}

/// A picture from a decoder that has no way to report damage.
fn clean(image: PixelContainer) -> Decoded {
    Decoded {
        image,
        damaged: false,
    }
}

/// The held limit as the codecs count it.
fn pixel_limit(max_pixels: u64) -> usize {
    usize::try_from(held(max_pixels)).unwrap_or(usize::MAX)
}

/// `image-codec-jpeg`.
#[derive(Clone, Copy, Debug)]
pub struct Jpeg {
    /// Refuse, before decoding, a file that declares more pixels. Values over
    /// [`MAX_ADAPTER_PIXELS`] count as that.
    pub max_pixels: u64,
}

impl CodecUnderTest for Jpeg {
    fn format(&self) -> Format {
        Format::Jpeg
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        let limits = image_codec_jpeg::DecodeLimits {
            max_pixels: pixel_limit(self.max_pixels),
            ..image_codec_jpeg::DecodeLimits::default()
        };
        decode_with(Format::Jpeg, self.max_pixels, bytes, |bytes| {
            image_codec_jpeg::decode_jpeg_detailed(bytes, &limits)
                .map(|decoded| Decoded {
                    damaged: decoded.warnings.truncated || decoded.warnings.corrupt,
                    image: decoded.image,
                })
                .map_err(|error| error.to_string())
        })
    }
}

/// `image-codec-gif`.
#[derive(Clone, Copy, Debug)]
pub struct Gif {
    /// Refuse, before decoding, a file that declares more pixels. Values over
    /// [`MAX_ADAPTER_PIXELS`] count as that.
    pub max_pixels: u64,
}

impl CodecUnderTest for Gif {
    fn format(&self) -> Format {
        Format::Gif
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        let limits = image_codec_gif::DecodeLimits {
            max_pixels: pixel_limit(self.max_pixels),
            ..image_codec_gif::DecodeLimits::default()
        };
        decode_with(Format::Gif, self.max_pixels, bytes, |bytes| {
            image_codec_gif::try_decode_gif_with_limits(bytes, &limits)
                .map(clean)
                .map_err(|error| error.to_string())
        })
    }
}

/// The `png` crate.
#[derive(Clone, Copy, Debug)]
pub struct Png {
    /// Refuse, before decoding, a file that declares more pixels. Values over
    /// [`MAX_ADAPTER_PIXELS`] count as that.
    pub max_pixels: u64,
}

impl CodecUnderTest for Png {
    fn format(&self) -> Format {
        Format::Png
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        decode_with(Format::Png, self.max_pixels, bytes, |bytes| {
            png::decode_png_rgba(bytes)
                .map(|(width, height, data)| PixelContainer {
                    width,
                    height,
                    data,
                })
                .map(clean)
        })
    }
}
