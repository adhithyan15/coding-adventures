//! The fault and degradation matrix (see README).
//!
//! Each fault is applied to every symbology at several strengths. The rule is
//! the same everywhere: the decoder may read the label correctly or report
//! nothing, but must **never** report something else. Where a fault is mild
//! enough to be survivable, we also require the read.

mod common;

use barcode_decode_1d::{decode_image, CheckStatus, DecodeOptions, Symbology};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use common::{print_modules, sample_label, Label, Picture, Print, ALL};

fn clean(label: &Label) -> Picture {
    print_modules(&label.modules, Print::default())
}

fn printed(label: &Label, print: Print) -> Picture {
    print_modules(&label.modules, print)
}

/// Several random payloads per symbology, not just one.
fn labels() -> Vec<Label> {
    let mut rng = SplitMix64::new(0xFA17);
    ALL.iter()
        .flat_map(|s| {
            let extra = common::random_label(*s, &mut rng);
            [sample_label(*s), extra]
        })
        .collect()
}

#[track_caller]
fn reads(label: &Label, picture: &Picture, what: &str) {
    let found = picture.decode();
    assert!(
        found.len() == 1 && label.matches(&found[0]),
        "{what}: {:?} was not read",
        label.symbology
    );
}

#[track_caller]
fn never_misreads(label: &Label, picture: &Picture, what: &str) {
    let found = picture.decode();
    assert!(
        found.iter().all(|d| label.matches(d)),
        "{what}: {:?} was misread",
        label.symbology
    );
}

#[track_caller]
fn rejects(picture: &Picture, what: &str) {
    assert!(picture.decode().is_empty(), "{what}: something was read");
}

#[test]
fn blur() {
    for label in labels() {
        let picture = printed(
            &label,
            Print {
                module: 4.0,
                ..Print::default()
            },
        );
        reads(&label, &picture.blur(2), "blur x2");
        for passes in 3..16 {
            never_misreads(&label, &picture.blur(passes), "heavy blur");
        }
        for passes in 1..8 {
            never_misreads(&label, &clean(&label).blur(passes), "blur at 3 px");
        }
    }
}

#[test]
fn noise() {
    for label in labels() {
        reads(&label, &clean(&label).noise(20.0, 1), "noise 20");
        for (seed, sigma) in [35.0, 50.0, 70.0, 90.0, 130.0].into_iter().enumerate() {
            never_misreads(
                &label,
                &clean(&label).noise(sigma, seed as u64),
                "heavy noise",
            );
        }
    }
}

#[test]
fn low_contrast() {
    for label in labels() {
        reads(
            &label,
            &clean(&label).contrast(100, 150),
            "contrast 50 levels",
        );
        for white in [135, 125, 118, 112, 104] {
            let faint = clean(&label).contrast(100, white).noise(3.0, 2);
            never_misreads(&label, &faint, "faint print");
        }
        never_misreads(&label, &clean(&label).contrast(120, 130), "ten grey levels");
        rejects(&clean(&label).contrast(124, 128), "no contrast");
    }
}

#[test]
fn uneven_light() {
    for label in labels() {
        reads(&label, &clean(&label).gradient(0.3), "light falls to 30%");
        for dim in [0.2, 0.12, 0.08, 0.04] {
            never_misreads(&label, &clean(&label).gradient(dim), "deep shadow");
        }
    }
}

#[test]
fn skew() {
    for label in labels() {
        for angle in [-5.0, 5.0] {
            let tall = Print {
                angle,
                bar_height: 180,
                ..Print::default()
            };
            reads(&label, &printed(&label, tall), "skew 5 degrees");
        }
        for angle in [8.0, 12.0, 20.0, 35.0, 45.0, 60.0] {
            let picture = printed(
                &label,
                Print {
                    angle,
                    ..Print::default()
                },
            );
            never_misreads(&label, &picture, "large skew");
        }
    }
}

#[test]
fn rotation() {
    for label in labels() {
        let turned = clean(&label).quarter_turn();
        reads(&label, &turned, "90 degrees");
        reads(&label, &turned.quarter_turn(), "180 degrees");
        reads(&label, &turned.quarter_turn().quarter_turn(), "270 degrees");
    }
}

#[test]
fn bar_growth() {
    for label in labels() {
        for growth in [-0.25, 0.25] {
            let print = Print {
                module: 4.0,
                growth: growth * 4.0,
                ..Print::default()
            };
            reads(&label, &printed(&label, print), "growth 25% of a module");
        }
        for growth in [-0.8, -0.6, -0.45, 0.45, 0.6, 0.8] {
            let print = Print {
                module: 4.0,
                growth: growth * 4.0,
                ..Print::default()
            };
            never_misreads(&label, &printed(&label, print), "extreme growth");
        }
    }
}

#[test]
fn partial_occlusion() {
    let mut rng = SplitMix64::new(77);
    for label in labels() {
        let picture = clean(&label);
        let (w, h) = (picture.width, picture.height);
        // A corner sticker leaves enough rows untouched to read the whole code.
        reads(
            &label,
            &picture.occlude(w / 2, 0, w / 4, h / 3, 255),
            "corner sticker",
        );
        // Random blobs, any shade, covering part of the height.
        for _ in 0..60 {
            let (bw, bh) = (4 + rng.bounded(w as u64 / 2), 4 + rng.bounded(h as u64 - 4));
            let blob = picture.occlude(
                rng.bounded(w as u64) as usize,
                rng.bounded(h as u64) as usize,
                bw as usize,
                bh as usize,
                [0, 90, 255][rng.bounded(3) as usize],
            );
            never_misreads(&label, &blob, "blob");
        }
        // A dark bar across the whole height destroys every scanline.
        never_misreads(&label, &picture.occlude(w / 2, 0, 25, h, 0), "black stripe");
    }
}

#[test]
fn glare_over_the_full_height() {
    // ITF is the documented exception: with no checksum, covering its end with
    // white over the whole height can look like a shorter code.
    for label in labels() {
        let picture = clean(&label);
        for from in (0..picture.width).step_by(3) {
            let washed = picture.occlude(from, 0, picture.width, picture.height, 255);
            if label.symbology == Symbology::Itf {
                let options = DecodeOptions {
                    require_itf_check_digit: true,
                    ..DecodeOptions::default()
                };
                for found in decode_image(washed.image(), &options).unwrap() {
                    assert_eq!(
                        found.check,
                        barcode_decode_1d::CheckStatus::ConsistentOptional
                    );
                }
                for found in washed.decode() {
                    assert!(label.text.starts_with(&found.text), "not even a prefix");
                }
            } else {
                never_misreads(&label, &washed, "glare");
            }
        }
    }
}

#[test]
fn missing_quiet_zone() {
    for label in labels() {
        let tight = printed(
            &label,
            Print {
                quiet: 2.0,
                ..Print::default()
            },
        );
        let boxed = {
            // Black on both sides, two modules from the bars.
            let mut framed = tight.occlude(0, 0, 1, tight.height, 0);
            framed = framed.occlude(tight.width - 3, 0, 3, tight.height, 0);
            framed
        };
        rejects(&boxed, "2-module quiet zone");
        rejects(
            &printed(
                &label,
                Print {
                    quiet: 0.0,
                    ..Print::default()
                },
            )
            .crop(2, 40),
            "none",
        );
    }
}

#[test]
fn truncated_code() {
    for label in labels() {
        let picture = clean(&label);
        // The code runs out of the frame: cut at every few pixels, both ends.
        let quiet = 30;
        for keep in (8..picture.width - quiet - 4).step_by(3) {
            rejects(&picture.crop(0, keep), "right end missing");
            rejects(
                &picture.crop(picture.width - keep, keep),
                "left end missing",
            );
        }
    }
}

#[test]
fn two_codes_in_one_frame() {
    let all = labels();
    for pair in all.windows(2) {
        let (first, second) = (&pair[0], &pair[1]);
        let stacked = clean(first).stack(&clean(second));
        let found = stacked.decode();
        assert_eq!(
            found.len(),
            2,
            "{:?} {:?}",
            first.symbology,
            second.symbology
        );
        assert!(found.iter().any(|d| first.matches(d)));
        assert!(found.iter().any(|d| second.matches(d)));
    }
    // Side by side on the same rows.
    let (a, b) = (clean(&all[0]), clean(&all[4]));
    let mut wide = Picture::blank(a.width + b.width, a.height.max(b.height), 255);
    for (source, left) in [(&a, 0), (&b, a.width)] {
        for y in 0..source.height {
            for x in 0..source.width {
                wide.data[y * wide.width + left + x] = source.at(x, y);
            }
        }
    }
    let found = wide.decode();
    assert_eq!(found.len(), 2);
    assert!(found.iter().any(|d| all[0].matches(d)));
    assert!(found.iter().any(|d| all[4].matches(d)));
}

#[test]
fn mirrored_image() {
    for label in labels() {
        let picture = clean(&label).mirrored();
        reads(&label, &picture, "mirrored");
        assert!(picture.decode()[0].reversed);
    }
}

#[test]
fn inverted_white_on_black() {
    for label in labels() {
        never_misreads(&label, &clean(&label).inverted(), "inverted");
        for module in [2.0, 4.0, 5.0] {
            let print = Print {
                module,
                ..Print::default()
            };
            never_misreads(&label, &printed(&label, print).inverted(), "inverted");
        }
    }
}

#[test]
fn random_noise() {
    let mut rng = SplitMix64::new(0x0153);
    for _ in 0..200 {
        let (w, h) = (
            64 + rng.bounded(300) as usize,
            16 + rng.bounded(80) as usize,
        );
        let mut picture = Picture::blank(w, h, 0);
        picture
            .data
            .iter_mut()
            .for_each(|p| *p = rng.bounded(256) as u8);
        rejects(&picture, "white noise");
        rejects(&picture.blur(1), "soft noise");
    }
}

/// The hardest noise: random vertical stripes, identical on every row, so
/// agreement between scanlines cannot help. Framed by quiet zones.
#[test]
fn random_stripes() {
    let mut rng = SplitMix64::new(0x57B1);
    for trial in 0..4000 {
        let elements = 2 * (8 + rng.bounded(30) as usize) + 1;
        let top = if trial % 2 == 0 { 2 } else { 4 };
        let modules: Vec<u32> = (0..elements).map(|_| 1 + rng.bounded(top) as u32).collect();
        let print = Print {
            module: 2.0,
            bar_height: 12,
            ..Print::default()
        };
        rejects(&print_modules(&modules, print), "stripes");
    }
}

#[test]
fn hostile_dimensions_and_stride() {
    use barcode_decode_1d::{decode_scanline, DecodeError, GrayImage, MAX_DIMENSION};
    let data = vec![0u8; 100];
    let options = DecodeOptions::default();
    let check = |width, height, stride| {
        let image = GrayImage {
            data: &data,
            width,
            height,
            stride,
        };
        decode_image(image, &options)
    };
    assert_eq!(check(0, 10, 10), Err(DecodeError::EmptyImage));
    assert_eq!(check(10, 0, 10), Err(DecodeError::EmptyImage));
    assert_eq!(
        check(usize::MAX, 2, usize::MAX),
        Err(DecodeError::DimensionTooLarge)
    );
    assert_eq!(check(2, usize::MAX, 2), Err(DecodeError::DimensionTooLarge));
    assert_eq!(
        check(MAX_DIMENSION, MAX_DIMENSION, MAX_DIMENSION),
        Err(DecodeError::DimensionTooLarge)
    );
    assert_eq!(
        check(10, 10, usize::MAX),
        Err(DecodeError::DimensionTooLarge)
    );
    assert_eq!(check(10, 5, 9), Err(DecodeError::StrideTooSmall));
    assert_eq!(check(10, 11, 10), Err(DecodeError::BufferTooSmall));
    assert_eq!(check(10, 10, 10), Ok(vec![]));
    assert_eq!(check(1, 100, 1), Ok(vec![]));
    assert_eq!(check(100, 1, 100), Ok(vec![]));
    for bad in [
        DecodeOptions {
            scanlines: 0,
            ..options
        },
        DecodeOptions {
            scanlines: 65,
            ..options
        },
        DecodeOptions {
            min_confirmations: 0,
            ..options
        },
        DecodeOptions {
            min_confirmations: 26,
            ..options
        },
        DecodeOptions {
            min_itf_digits: 0,
            ..options
        },
        DecodeOptions {
            min_itf_digits: 5,
            ..options
        },
        DecodeOptions {
            min_itf_digits: 82,
            ..options
        },
    ] {
        let image = GrayImage {
            data: &data,
            width: 10,
            height: 10,
            stride: 10,
        };
        assert_eq!(decode_image(image, &bad), Err(DecodeError::InvalidOptions));
        assert_eq!(
            decode_scanline(&data, &bad),
            Err(DecodeError::InvalidOptions)
        );
    }
    assert_eq!(decode_scanline(&[], &options), Err(DecodeError::EmptyImage));
    assert_eq!(
        decode_scanline(&vec![0; MAX_DIMENSION + 1], &options),
        Err(DecodeError::DimensionTooLarge)
    );
    assert!(!DecodeError::BufferTooSmall.to_string().is_empty());
}

/// Camera buffers pad their rows; the padding must be ignored.
#[test]
fn padded_stride_and_single_scanline() {
    use barcode_decode_1d::{decode_scanline, GrayImage};
    for label in labels() {
        let picture = clean(&label);
        let stride = picture.width + 13;
        let mut data = Vec::new();
        for row in picture.data.chunks(picture.width) {
            data.extend_from_slice(row);
            data.extend(std::iter::repeat_n(0u8, 13));
        }
        data.truncate(data.len() - 13);
        let image = GrayImage {
            data: &data,
            width: picture.width,
            height: picture.height,
            stride,
        };
        assert_eq!(
            decode_image(image, &DecodeOptions::default()).unwrap(),
            picture.decode()
        );

        let middle = picture
            .data
            .chunks(picture.width)
            .nth(picture.height / 2)
            .unwrap();
        let found = decode_scanline(middle, &DecodeOptions::default()).unwrap();
        assert!(found.len() == 1 && label.matches(&found[0]));
        assert_eq!(found[0].confirmations, 1);
    }
}

#[test]
fn options_select_symbologies_and_agreement() {
    use barcode_decode_1d::SymbologySet;
    for label in labels() {
        let picture = clean(&label);
        let run = |options: DecodeOptions| decode_image(picture.image(), &options).unwrap();
        let only = SymbologySet::NONE.with(label.symbology);
        let found = run(DecodeOptions {
            symbologies: only,
            ..Default::default()
        });
        assert!(found.len() == 1 && label.matches(&found[0]));
        let none = DecodeOptions {
            symbologies: SymbologySet::NONE,
            ..Default::default()
        };
        assert!(run(none).is_empty());
        let one_line = DecodeOptions {
            scanlines: 1,
            min_confirmations: 1,
            scan_vertical: false,
            ..Default::default()
        };
        assert!(run(one_line).iter().all(|d| label.matches(d)));
    }
}

/// The decoder keeps no state: whatever a bad frame did, the next good frame
/// reads exactly as before.
#[test]
fn no_state_leaks_between_frames() {
    let mut rng = SplitMix64::new(3);
    let label = sample_label(Symbology::Code128);
    let good = clean(&label);
    let expected = good.decode();
    assert_eq!(expected.len(), 1);
    let mut noise = Picture::blank(640, 480, 0);
    noise
        .data
        .iter_mut()
        .for_each(|p| *p = rng.bounded(256) as u8);
    for bad in [
        noise,
        good.inverted(),
        good.blur(20),
        good.crop(0, good.width / 2),
        Picture::blank(1, 1, 0),
    ] {
        let _ = bad.decode();
        assert_eq!(good.decode(), expected);
    }
}

/// Agreement must come from independent evidence. A scanline averages up to
/// five rows, so in a picture a few rows high every "scanline" averages the
/// same rows: one measurement repeated is not two that agree (CWE-20).
#[test]
fn thin_pictures_cannot_agree_with_themselves() {
    for label in labels() {
        let full = clean(&label);
        let row = full.height / 2;
        for height in 1..=5 {
            let mut thin = Picture::blank(full.width, height, 255);
            for y in 0..height {
                for x in 0..full.width {
                    thin.data[y * full.width + x] = full.at(x, row);
                }
            }
            rejects(&thin, "thin picture");
        }
    }
}

/// CWE-20/1284 and CWE-190 at the boundary: each limit is accepted, one past it
/// is a typed error, and `usize::MAX` cannot wrap any size calculation.
#[test]
fn every_limit_is_exact() {
    use barcode_decode_1d::{
        decode_scanline, DecodeError, GrayImage, MAX_DIMENSION, MAX_PIXELS, MAX_SCANLINES,
        MAX_STRIDE,
    };
    let data = vec![255u8; 4 * MAX_STRIDE];
    let options = DecodeOptions::default();
    let run = |len: usize, width, height, stride| {
        let image = GrayImage {
            data: &data[..len],
            width,
            height,
            stride,
        };
        decode_image(image, &options).map(|found| found.len())
    };
    let all = data.len();
    let big = Err(DecodeError::DimensionTooLarge);
    assert_eq!(run(all, MAX_DIMENSION, 4, MAX_STRIDE), Ok(0));
    assert_eq!(run(all, MAX_DIMENSION + 1, 1, MAX_STRIDE), big);
    assert_eq!(run(all, 1, MAX_DIMENSION + 1, 1), big);
    assert_eq!(run(all, 1, 1, MAX_STRIDE + 1), big);
    assert_eq!(
        run(
            all,
            MAX_DIMENSION,
            MAX_PIXELS / MAX_DIMENSION + 1,
            MAX_DIMENSION
        ),
        big
    );
    assert_eq!(run(all, usize::MAX, usize::MAX, usize::MAX), big);
    assert_eq!(run(all, 2, 2, usize::MAX), big);
    // Exactly enough bytes, then one too few.
    assert_eq!(run(10 + 3, 3, 2, 10), Ok(0));
    assert_eq!(run(10 + 2, 3, 2, 10), Err(DecodeError::BufferTooSmall));

    let line = |len| decode_scanline(&data[..len], &options).map(|found| found.len());
    assert_eq!(line(MAX_DIMENSION), Ok(0));
    assert_eq!(line(MAX_DIMENSION + 1), big);
    assert_eq!(line(0), Err(DecodeError::EmptyImage));

    for bad in [
        DecodeOptions {
            scanlines: 0,
            ..options
        },
        DecodeOptions {
            scanlines: MAX_SCANLINES + 1,
            ..options
        },
        DecodeOptions {
            min_confirmations: 0,
            ..options
        },
        DecodeOptions {
            min_itf_digits: u8::MAX,
            ..options
        },
    ] {
        assert_eq!(
            decode_scanline(&data[..1], &bad),
            Err(DecodeError::InvalidOptions)
        );
    }
}

/// A documented limit, pinned so that it cannot change unnoticed.
///
/// White over the whole height of a symbol damages every scanline alike, so
/// agreement between scanlines adds nothing and only the check character is
/// left. It lets about one wrong message in 103 through (Code 128), and here
/// these three stripes make one: a `Verified` read of something never printed.
/// If a stricter matcher starts refusing it, change this test and the README.
#[test]
fn full_height_damage_can_get_past_the_code128_check_character() {
    let runs = code128::expand_code128_runs("z!nqus^^~3lu").unwrap();
    let print = Print {
        quiet: 12.0, // 36 px
        bar_height: 30,
        ..Print::default()
    };
    // Drawn directly: `print_modules` adds rows and columns of its own.
    let (module, quiet) = (3, 36);
    let modules = common::modules_of(&runs);
    let width = 2 * quiet + module * modules.iter().sum::<u32>() as usize;
    assert_eq!(width, 573);
    let mut picture = Picture::blank(width, print.bar_height, 255);
    let mut x = quiet;
    for (index, m) in modules.iter().enumerate() {
        let next = x + module * *m as usize;
        if index % 2 == 0 {
            picture = picture.occlude(x, 0, next - x, print.bar_height, 0);
        }
        x = next;
    }
    let read = |picture: &Picture| {
        picture
            .decode()
            .into_iter()
            .map(|d| (d.text, d.check))
            .collect::<Vec<_>>()
    };
    let clean = read(&picture);
    assert_eq!(clean.len(), 1);
    assert_eq!(clean[0].0, "z!nqus^^~3lu");

    // Columns, first and last included.
    for (first, last) in [(239, 245), (298, 300), (217, 220)] {
        picture = picture.occlude(first, 0, last - first + 1, print.bar_height, 255);
    }
    assert_eq!(
        read(&picture),
        [("z!nqh(^^~3lu".to_string(), CheckStatus::Verified)]
    );
}
