//! Properties of the public API over seeded random images and streams.

mod support;

use std::collections::HashSet;

use image_codec_gif::{try_decode_gif, try_encode_gif, GifEncodeError, MAX_PIXELS};
use pixel_container::PixelContainer;
use support::Rng;

/// An image drawing from `colors` random colors; with `holes`, about one
/// pixel in five is transparent.
fn random_image(rng: &mut Rng, colors: u32, holes: bool) -> PixelContainer {
    let palette: Vec<[u8; 3]> = (0..colors)
        .map(|_| [0; 3].map(|_| rng.below(256) as u8))
        .collect();
    let (width, height) = (1 + rng.below(48), 1 + rng.below(48));
    let mut image = PixelContainer::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = palette[rng.below(colors) as usize];
            let alpha = if holes && rng.below(5) == 0 {
                rng.below(128)
            } else {
                128 + rng.below(128)
            };
            image.set_pixel(x, y, r, g, b, alpha as u8);
        }
    }
    image
}

/// What GIF can keep of an RGBA pixel: alpha is one bit.
fn normalized(pixel: (u8, u8, u8, u8)) -> (u8, u8, u8, u8) {
    if pixel.3 < 128 {
        (0, 0, 0, 0)
    } else {
        (pixel.0, pixel.1, pixel.2, 255)
    }
}

/// Up to 256 colors (255 when a slot is needed for transparency) round-trip
/// exactly, whatever the size and palette.
#[test]
fn indexed_images_round_trip_exactly() {
    let mut rng = Rng::new(0x51DE);
    for case in 0..600 {
        let holes = case % 2 == 0;
        let limit = if holes { 255 } else { 256 };
        // Every seventh case sits right on the palette limit.
        let colors = if case % 7 == 0 { limit } else { 1 + rng.below(limit) };
        let image = random_image(&mut rng, colors, holes);
        let bytes = try_encode_gif(&image).unwrap();
        let decoded = try_decode_gif(&bytes).unwrap();
        assert_eq!((decoded.width, decoded.height), (image.width, image.height));
        for y in 0..image.height {
            for x in 0..image.width {
                assert_eq!(
                    decoded.pixel_at(x, y),
                    normalized(image.pixel_at(x, y)),
                    "case {case} at ({x},{y})"
                );
            }
        }
        let magic: &[u8] = if (0..image.data.len() / 4).any(|i| image.data[4 * i + 3] < 128) {
            b"GIF89a"
        } else {
            b"GIF87a"
        };
        assert_eq!(&bytes[..6], magic, "case {case}");
    }
}

/// Any image, however colorful, keeps its size and its transparency mask and
/// uses at most 256 colors.
#[test]
fn quantized_images_keep_size_mask_and_palette_bound() {
    let mut rng = Rng::new(0xC01);
    for case in 0..30 {
        let mut image = PixelContainer::new(20 + rng.below(40), 20 + rng.below(40));
        for (i, byte) in image.data.iter_mut().enumerate() {
            *byte = rng.below(256) as u8;
            if i % 4 == 3 && case % 2 == 0 {
                *byte = 255;
            }
        }
        let decoded = try_decode_gif(&try_encode_gif(&image).unwrap()).unwrap();
        assert_eq!((decoded.width, decoded.height), (image.width, image.height));
        let mut colors = HashSet::new();
        for (got, want) in decoded.data.chunks(4).zip(image.data.chunks(4)) {
            assert_eq!(got[3] == 0, want[3] < 128, "case {case}");
            colors.insert(got.to_vec());
        }
        assert!(colors.len() <= 256, "case {case}: {}", colors.len());
    }
}

/// Seeded fuzz of `try_encode_gif` over the container's public fields: it never
/// panics, and what it accepts decodes to an image of the same size.
/// CWE-20, CWE-129, CWE-190, CWE-197, CWE-789.
#[test]
fn encoder_fuzz_over_arbitrary_containers() {
    const SIDES: [u32; 10] = [
        0, 1, 2, 4096, 65535, 65536, 70_000, 1 << 24, 1 << 31, u32::MAX,
    ];
    let mut rng = Rng::new(0xF022);
    for _ in 0..4000 {
        let mut side = || {
            if rng.below(2) == 0 {
                SIDES[rng.below(SIDES.len() as u32) as usize]
            } else {
                rng.below(12)
            }
        };
        let (width, height) = (side(), side());
        let exact = u64::from(width).saturating_mul(u64::from(height)).saturating_mul(4);
        // The exact length when it is small, give or take a few bytes.
        let len = if exact <= 1024 && rng.below(3) != 0 {
            exact as usize
        } else {
            rng.below(600) as usize
        };
        let data = (0..len).map(|_| rng.below(256) as u8).collect();
        let image = PixelContainer {
            width,
            height,
            data,
        };
        match try_encode_gif(&image) {
            Ok(bytes) => {
                assert_eq!(len as u64, exact);
                let decoded = try_decode_gif(&bytes).unwrap();
                assert_eq!((decoded.width, decoded.height), (width, height));
            }
            Err(GifEncodeError::ZeroDimension { .. }) => assert!(width == 0 || height == 0),
            Err(GifEncodeError::DimensionTooLarge { .. }) => {
                assert!(width > 65535 || height > 65535)
            }
            Err(GifEncodeError::TooManyPixels { .. }) => {
                assert!(exact / 4 > MAX_PIXELS as u64)
            }
            Err(GifEncodeError::DataLength { expected, actual }) => {
                assert_eq!((expected as u64, actual), (exact, len));
                assert_ne!(expected, actual);
            }
        }
    }
}

/// Cutting a valid file anywhere never yields an image.
#[test]
fn every_proper_prefix_is_refused() {
    let mut rng = Rng::new(5);
    for holes in [false, true] {
        let bytes = try_encode_gif(&random_image(&mut rng, 7, holes)).unwrap();
        for len in 0..bytes.len() {
            assert!(try_decode_gif(&bytes[..len]).is_err(), "prefix {len}");
        }
    }
}
