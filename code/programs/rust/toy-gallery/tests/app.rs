//! The upload flow: behaviour, limits, fault injection into the store, the
//! clock and the codec, and properties.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use gallery_corpus::StoreError;
use image_oracle::{Decoded, Refusal};
use paint_codec_png::decode_png;
use support::{gif, picture, At, Fixed, Rng, Shelf, StoreFault, STORE_FAULTS};
use toy_gallery::app::{ingest, thumbnail, GalleryLimits, IngestError, Post, Upload};
use toy_gallery::codecs::{Gif, Jpeg};
use toy_gallery::probe::{declared_pixels, sniff};

const JPEG: Jpeg = Jpeg {
    max_pixels: 1 << 24,
};
const GIF: Gif = Gif {
    max_pixels: 1 << 24,
};

fn upload(bytes: &[u8]) -> Upload<'_> {
    Upload {
        name: "cat.gif",
        caption: "a cat",
        bytes,
    }
}

fn post(shelf: &mut Shelf, limits: &GalleryLimits, bytes: &[u8]) -> Result<Post, IngestError> {
    ingest(shelf, &At(5), &[&JPEG, &GIF], limits, &upload(bytes))
}

#[test]
fn an_upload_is_decoded_thumbnailed_exported_and_recorded() {
    let file = gif(100, 50, 90);
    let mut shelf = Shelf::default();
    let posted = post(&mut shelf, &GalleryLimits::default(), &file).unwrap();
    assert_eq!(
        (posted.width, posted.height, posted.posted_ms),
        (100, 50, 5)
    );
    let items = shelf.items.borrow().clone();
    let item = |suffix: &str| items[&format!("{}.{suffix}", posted.digest)].clone();
    assert_eq!(item("orig"), file);
    let full = decode_png(&item("png")).unwrap();
    assert_eq!((full.width, full.height), (100, 50));
    assert_eq!(&full.data[..4], &[90, 90, 90, 255]);
    let small = decode_png(&item("thumb.png")).unwrap();
    assert_eq!((small.width, small.height), (64, 32));
    assert_eq!(item("post"), b"v1\t100\t50\t5\tcat.gif\ta cat\n".to_vec());
    // The same file again is the same post, and nothing is written.
    let before = shelf.calls.borrow().len();
    let again = ingest(
        &mut shelf,
        &At(99),
        &[&GIF],
        &GalleryLimits::default(),
        &upload(&file),
    );
    assert_eq!(again, Ok(posted));
    assert_eq!(shelf.calls.borrow().len(), before + 2); // list, read
}

#[test]
fn a_jpeg_is_posted_too() {
    let store = toy_gallery::host::DirStore::new(support::corpus_dir());
    let file =
        gallery_corpus::ByteStore::read(&store, "jpeg/jpeg-444-r0-9x7.jpg", 1 << 20).unwrap();
    let posted = post(&mut Shelf::default(), &GalleryLimits::default(), &file).unwrap();
    assert_eq!((posted.width, posted.height), (9, 7));
}

#[test]
fn every_limit_at_its_boundary() {
    let file = gif(8, 4, 1);
    let limits = GalleryLimits::default();
    let text = |n: usize| "x".repeat(n);
    for (name_bytes, ok) in [(254, true), (255, true), (256, false)] {
        let name = text(name_bytes);
        let request = Upload {
            name: &name,
            caption: "",
            bytes: &file,
        };
        let result = ingest(&mut Shelf::default(), &At(0), &[&GIF], &limits, &request);
        assert_eq!(result.is_ok(), ok);
        if !ok {
            assert_eq!(result, Err(IngestError::BadName));
        }
    }
    for (bytes, ok) in [(1999, true), (2000, true), (2001, false)] {
        let caption = text(bytes);
        let request = Upload {
            name: "",
            caption: &caption,
            bytes: &file,
        };
        let result = ingest(&mut Shelf::default(), &At(0), &[&GIF], &limits, &request);
        assert_eq!(result.is_ok(), ok);
    }
    for (max, ok) in [
        (file.len() - 1, false),
        (file.len(), true),
        (file.len() + 1, true),
    ] {
        let limits = GalleryLimits {
            max_input_bytes: max,
            ..limits
        };
        let result = post(&mut Shelf::default(), &limits, &file);
        assert_eq!(result.is_ok(), ok);
    }
    for (max, ok) in [(31, false), (32, true), (33, true)] {
        let limits = GalleryLimits {
            max_pixels: max,
            ..limits
        };
        let result = post(&mut Shelf::default(), &limits, &file);
        assert_eq!(result.is_ok(), ok);
        if !ok {
            assert_eq!(result, Err(IngestError::TooManyPixels));
        }
    }
    let mut shelf = Shelf::default();
    let small = GalleryLimits {
        max_posts: 1,
        ..limits
    };
    assert!(post(&mut shelf, &small, &file).is_ok());
    assert_eq!(
        post(&mut shelf, &small, &gif(8, 4, 2)),
        Err(IngestError::Full)
    );
    let mut shelf = Shelf::default();
    let total = GalleryLimits {
        max_total_pixels: 64,
        ..limits
    };
    assert!(post(&mut shelf, &total, &file).is_ok());
    assert!(post(&mut shelf, &total, &gif(8, 4, 2)).is_ok());
    assert_eq!(
        post(&mut shelf, &total, &gif(8, 4, 3)),
        Err(IngestError::Full)
    );
}

#[test]
fn refusals_are_typed() {
    let file = gif(2, 2, 1);
    let run = |codec: &Fixed, limits: GalleryLimits, bytes: &[u8]| {
        let mut shelf = Shelf::default();
        let result = ingest(&mut shelf, &At(0), &[codec], &limits, &upload(bytes));
        assert!(
            shelf.items.borrow().is_empty(),
            "nothing is stored on refusal"
        );
        result.unwrap_err()
    };
    let limits = GalleryLimits::default();
    let refuse = Fixed::new(|| Err(Refusal::new("bad block")));
    assert_eq!(run(&refuse, limits, b"PNG"), IngestError::UnknownFormat);
    // A JPEG with only a GIF codec registered.
    assert_eq!(
        run(&refuse, limits, b"\xff\xd8\xff"),
        IngestError::UnknownFormat
    );
    assert_eq!(
        run(&refuse, limits, &file),
        IngestError::Refused(Refusal::new("bad block"))
    );
    let panics = Fixed::new(|| panic!("injected"));
    assert_eq!(run(&panics, limits, &file), IngestError::DecoderFailed);
    let damaged = Fixed::new(|| {
        Ok(Decoded {
            image: picture(2, 2),
            damaged: true,
        })
    });
    assert_eq!(run(&damaged, limits, &file), IngestError::Damaged);
    // Lies: more pixels than declared, an empty picture, a short buffer.
    let huge = Fixed::new(|| {
        Ok(Decoded {
            image: picture(9, 9),
            damaged: false,
        })
    });
    let tight = GalleryLimits {
        max_pixels: 4,
        ..limits
    };
    assert_eq!(run(&huge, tight, &file), IngestError::TooManyPixels);
    let total = GalleryLimits {
        max_total_pixels: 4,
        ..limits
    };
    assert_eq!(run(&huge, total, &file), IngestError::Full);
    let empty = Fixed::new(|| {
        Ok(Decoded {
            image: picture(0, 0),
            damaged: false,
        })
    });
    assert_eq!(run(&empty, limits, &file), IngestError::DecoderFailed);
    let short = Fixed::new(|| {
        let mut image = picture(2, 2);
        image.data.pop();
        Ok(Decoded {
            image,
            damaged: false,
        })
    });
    assert_eq!(run(&short, limits, &file), IngestError::DecoderFailed);
}

#[test]
fn every_error_has_words() {
    let errors = [
        IngestError::BadName,
        IngestError::BadCaption,
        IngestError::TooLarge,
        IngestError::UnknownFormat,
        IngestError::TooManyPixels,
        IngestError::Full,
        IngestError::Refused(Refusal::new("why")),
        IngestError::Damaged,
        IngestError::DecoderFailed,
        IngestError::CorruptRecord,
        IngestError::Store(StoreError::Io),
    ];
    for error in errors {
        assert!(!error.to_string().is_empty());
        let has_source = matches!(error, IngestError::Store(_));
        assert_eq!(std::error::Error::source(&error).is_some(), has_source);
    }
}

/// A gallery holding one other post, so that every call site is reached.
fn stocked() -> Shelf {
    let mut shelf = Shelf::default();
    post(&mut shelf, &GalleryLimits::default(), &gif(2, 2, 7)).unwrap();
    shelf.calls.borrow_mut().clear();
    shelf
}

#[test]
fn fault_gallerystore_every_call_site() {
    let limits = GalleryLimits::default();
    let file = gif(3, 3, 1);
    let mut clean = stocked();
    post(&mut clean, &limits, &file).unwrap();
    let calls = clean.calls.borrow().clone();
    assert_eq!(
        calls,
        [
            "list",
            "read",
            "write orig",
            "write png",
            "write thumb.png",
            "write post"
        ]
    );
    for (at, call) in calls.iter().enumerate() {
        for fault in STORE_FAULTS {
            let mut shelf = stocked();
            shelf.at = Some((at, fault));
            let posts = |s: &Shelf| {
                s.items
                    .borrow()
                    .keys()
                    .filter(|k| k.ends_with(".post"))
                    .count()
            };
            let result = post(&mut shelf, &limits, &file);
            if call.starts_with("write") && fault == StoreFault::Garbage {
                assert!(result.is_ok()); // a write has nothing to lie about
                continue;
            }
            let expected = match fault {
                StoreFault::Fail(error) => IngestError::Store(error),
                StoreFault::Garbage if call == "read" => IngestError::CorruptRecord,
                StoreFault::Garbage => IngestError::Store(StoreError::NotFound),
            };
            assert_eq!(result, Err(expected), "{at} {call} {fault:?}");
            assert_eq!(posts(&shelf), 1, "no new post");
            // A list that invents a record is only found out by reading it.
            let invented = fault == StoreFault::Garbage && call == "list";
            let made = at + 1 + usize::from(invented);
            assert_eq!(shelf.calls.borrow().len(), made, "no work after failure");
            // The store works again: the same upload now succeeds.
            shelf.at = None;
            assert!(post(&mut shelf, &limits, &file).is_ok());
            assert_eq!(posts(&shelf), 2);
        }
    }
}

#[test]
fn fault_gallerystore_seeded_schedules() {
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        let mut shelf = stocked();
        for round in 0..6 {
            shelf.calls.borrow_mut().clear();
            shelf.at = Some((rng.below(8), STORE_FAULTS[rng.below(4)]));
            let _ = post(&mut shelf, &GalleryLimits::default(), &gif(3, 3, round));
        }
        // Every record that exists is complete.
        let items = shelf.items.borrow();
        for name in items.keys().filter(|k| k.ends_with(".post")) {
            let digest = name.trim_end_matches(".post");
            for suffix in ["orig", "png", "thumb.png"] {
                assert!(
                    items.contains_key(&format!("{digest}.{suffix}")),
                    "seed {seed}"
                );
            }
        }
    }
}

#[test]
fn fault_clock_every_call_site() {
    for now in [0, 1, u64::MAX - 1, u64::MAX] {
        let mut shelf = Shelf::default();
        let file = gif(2, 2, 1);
        let limits = GalleryLimits::default();
        let posted = ingest(&mut shelf, &At(now), &[&GIF], &limits, &upload(&file)).unwrap();
        assert_eq!(posted.posted_ms, now);
        // The record reads back.
        assert_eq!(post(&mut shelf, &limits, &file), Ok(posted));
    }
}

#[test]
fn fault_codecundertest_every_call_site() {
    // One decode per upload; refusals, panics and lies are in refusals_are_typed.
    let codec = Fixed::new(|| Err(Refusal::new("injected")));
    let result = ingest(
        &mut Shelf::default(),
        &At(0),
        &[&codec],
        &GalleryLimits::default(),
        &upload(&gif(1, 1, 1)),
    );
    assert!(matches!(result, Err(IngestError::Refused(_))));
    assert_eq!(codec.calls.get(), 1);
}

#[test]
fn thumbnails_fit_and_never_enlarge() {
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        let (w, h) = (1 + rng.below(200) as u32, 1 + rng.below(200) as u32);
        let edge = 1 + rng.below(80) as u32;
        let small = thumbnail(&picture(w, h), edge);
        assert!(small.width <= w && small.height <= h);
        assert!(small.width.max(small.height) <= edge.max(1));
        assert!(small.width >= 1 && small.height >= 1);
        assert_eq!(small.data.len() as u32, 4 * small.width * small.height);
    }
    assert_eq!(thumbnail(&picture(9, 9), 0), picture(9, 9));
}

#[test]
fn the_size_guard_reads_headers_the_way_decoders_do() {
    assert_eq!(sniff(b"GIF87a"), Some(gallery_corpus::Format::Gif));
    assert_eq!(sniff(b"GIF8"), None);
    use gallery_corpus::Format::{Gif, Jpeg};
    let jpeg =
        b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc0\0\x0b\x08\x01\x00\x02\x00\x01\x01\x11\x00\xff\xd9";
    assert_eq!(declared_pixels(Jpeg, jpeg), 256 * 512);
    for end in 0..jpeg.len() {
        assert!(declared_pixels(Jpeg, &jpeg[..end]) <= 256 * 512);
    }
    assert_eq!(declared_pixels(Jpeg, b"\xff\xd8\xff\xda\0\x02"), 0);
    assert_eq!(declared_pixels(Jpeg, b"\xff\xd8\xff\xc4\0\x08abcdef"), 0);
    assert_eq!(declared_pixels(Jpeg, b"\xff\xd8\xff\xdb\0\x01"), 0);
    // Screen 1x1, an extension, then a 300x200 frame with a local table.
    let mut file = b"GIF89a\x01\0\x01\0\0\0\0\x21\xf9\x04\0\0\0\0\0".to_vec();
    file.extend(b"\x2c\0\0\0\0\x2c\x01\xc8\0\x80");
    file.extend([0; 6]);
    file.extend(b"\x02\x01\x44\0\x2c\0\0\0\0\x90\x01\x90\x01\0\x02\0\x3b");
    assert_eq!(declared_pixels(Gif, &file), 400 * 400);
    for end in 0..file.len() {
        assert!(declared_pixels(Gif, &file[..end]) <= 400 * 400);
    }
}

#[test]
fn fuzz_probe_and_ingest_never_panic() {
    let seed_files = [
        gif(5, 5, 3),
        b"\xff\xd8\xff\xc0\0\x0b\x08\0\x08\0\x08\x01\x01\x11\0".to_vec(),
    ];
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        for _ in 0..100 {
            let mut bytes = seed_files[rng.below(2)].clone();
            for _ in 0..=rng.below(6) {
                let at = rng.below(bytes.len());
                if rng.below(5) == 0 {
                    bytes.truncate(at.max(1));
                } else {
                    bytes[at] = rng.next() as u8;
                }
            }
            let limits = GalleryLimits {
                max_pixels: 4096,
                ..GalleryLimits::default()
            };
            if let Ok(posted) = post(&mut Shelf::default(), &limits, &bytes) {
                assert!(u64::from(posted.width) * u64::from(posted.height) <= 4096);
            }
        }
    }
}

#[test]
fn fault_clock_seeded_schedules() {
    for seed in 0..32 {
        let now = Rng::new(seed).next();
        let mut shelf = Shelf::default();
        let file = gif(2, 2, 1);
        let posted = ingest(
            &mut shelf,
            &At(now),
            &[&GIF],
            &Default::default(),
            &upload(&file),
        );
        assert_eq!(posted.map(|p| p.posted_ms), Ok(now), "seed {seed}");
    }
}

#[test]
fn fault_codecundertest_seeded_schedules() {
    const ANSWERS: [fn() -> Result<Decoded, Refusal>; 4] = [
        || Err(Refusal::new("injected")),
        || panic!("injected"),
        || {
            Ok(Decoded {
                image: picture(2, 2),
                damaged: true,
            })
        },
        || {
            Ok(Decoded {
                image: picture(2, 2),
                damaged: false,
            })
        },
    ];
    for seed in 0..32 {
        let which = Rng::new(seed).below(4);
        let codec = Fixed::new(ANSWERS[which]);
        let mut shelf = Shelf::default();
        let result = ingest(
            &mut shelf,
            &At(0),
            &[&codec],
            &Default::default(),
            &upload(&gif(2, 2, 1)),
        );
        assert_eq!(result.is_ok(), which == 3, "seed {seed}");
        assert_eq!(shelf.items.borrow().is_empty(), which != 3, "seed {seed}");
    }
}
