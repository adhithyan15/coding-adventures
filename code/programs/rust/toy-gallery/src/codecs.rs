//! The decoders **as they are on main**, seen as [`CodecUnderTest`].
//!
//! All report a failure as a string and have no way to say "this file is
//! damaged but here is what I could read", so `damaged` is always `false`.
//! When the hardened JPEG decoder lands (pull request 23315), this adapter
//! should call `decode_jpeg_detailed` and pass its warnings through, in the
//! same change that deletes the rows of `known.tsv`.

use gallery_corpus::Format;
use image_oracle::{CodecUnderTest, Decoded, Refusal};
use pixel_container::PixelContainer;

use crate::probe::declared_pixels;

fn decode_with(
    format: Format,
    max_pixels: u64,
    bytes: &[u8],
    decode: fn(&[u8]) -> Result<PixelContainer, String>,
) -> Result<Decoded, Refusal> {
    if declared_pixels(format, bytes) > max_pixels {
        return Err(Refusal::new("declared size over the gallery limit"));
    }
    decode(bytes)
        .map(|image| Decoded {
            image,
            damaged: false,
        })
        .map_err(|message| Refusal::new(&message))
}

/// `image-codec-jpeg`.
#[derive(Clone, Copy, Debug)]
pub struct Jpeg {
    /// Refuse, before decoding, a file that declares more pixels.
    pub max_pixels: u64,
}

impl CodecUnderTest for Jpeg {
    fn format(&self) -> Format {
        Format::Jpeg
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        decode_with(
            Format::Jpeg,
            self.max_pixels,
            bytes,
            image_codec_jpeg::decode_jpeg,
        )
    }
}

/// `image-codec-gif`.
#[derive(Clone, Copy, Debug)]
pub struct Gif {
    /// Refuse, before decoding, a file that declares more pixels.
    pub max_pixels: u64,
}

impl CodecUnderTest for Gif {
    fn format(&self) -> Format {
        Format::Gif
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        decode_with(
            Format::Gif,
            self.max_pixels,
            bytes,
            image_codec_gif::decode_gif,
        )
    }
}

/// The `png` crate.
#[derive(Clone, Copy, Debug)]
pub struct Png {
    /// Refuse, before decoding, a file that declares more pixels.
    pub max_pixels: u64,
}

impl CodecUnderTest for Png {
    fn format(&self) -> Format {
        Format::Png
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        decode_with(Format::Png, self.max_pixels, bytes, |bytes| {
            png::decode_png_rgba(bytes).map(|(width, height, data)| PixelContainer {
                width,
                height,
                data,
            })
        })
    }
}
