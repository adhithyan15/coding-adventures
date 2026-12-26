//! BR10 exploit tests for image-oracle.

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

use gallery_corpus::{Manifest, ManifestLimits};
use image_oracle::codec::{attempt, MAX_REFUSAL_BYTES};
use image_oracle::known::{MAX_KNOWN_BYTES, MAX_KNOWN_ROWS};
use image_oracle::pnm::{self, PnmError};
use image_oracle::relations::prefixes;
use image_oracle::{
    check_corpus, compare, judge, tolerance_for, CompareError, Decoded, KnownError, KnownList,
    Metrics, Reference, ReferenceError, Refusal, RunLimits, Verdict,
};
use pixel_container::PixelContainer;
use support::{clean, grey, one_case, Fixed, Scripted};

fn sized(width: u32, height: u32) -> PixelContainer {
    PixelContainer {
        width,
        height,
        data: Vec::new(),
    }
}

#[test]
fn cwe_248_a_panicking_decoder_and_every_prefix_of_a_reference_are_contained() {
    let (store, manifest) = one_case();
    let panics = Scripted::new(|_, b| panic!("decoder bug on {} bytes", b.len()));
    let reference = Fixed::new(Ok(Reference::Damaged));
    let report = check_corpus(
        &manifest,
        &store,
        &[&panics],
        &reference,
        &KnownList::default(),
        RunLimits::default(),
    );
    assert!(report.outcomes.iter().all(|o| o.verdict == Verdict::Crash));
    let file = b"P6 2 1 255\n\x01\x02\x03\x04\x05\x06";
    for end in 0..file.len() {
        assert!(pnm::parse(&file[..end], 8).is_err(), "{end}");
    }
}

#[test]
fn cwe_190_a_reference_header_that_overflows_is_refused() {
    // The twin: the reader's size check with a 32-bit product. It takes this
    // 4-gigapixel header for a 65536-pixel picture and accepts its raster.
    let twin = |w: u32, h: u32, raster: usize| w.wrapping_mul(h) as usize * 3 == raster;
    let raster = vec![0; 3 * 65536];
    assert!(twin(65536, 65537, raster.len()));
    assert_eq!(
        pnm::from_raster(65536, 65537, 3, &raster, 1 << 24),
        Err(PnmError::Size)
    );
    assert_eq!(
        pnm::parse(b"P6 4294967295 4294967295 255\n", u64::MAX),
        Err(PnmError::Length)
    );
    assert_eq!(
        compare(&sized(u32::MAX, u32::MAX), &sized(u32::MAX, u32::MAX)),
        Err(CompareError::Buffer)
    );
}

#[test]
fn cwe_197_a_header_number_over_u32_is_not_truncated() {
    // The twin: the reader's digit loop with wrapping arithmetic reads
    // 2^32 + 1 as 1, and would then accept this one-pixel raster.
    let twin = b"4294967297".iter().fold(0u32, |value, digit| {
        value.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'))
    });
    assert_eq!(twin, 1);
    assert_eq!(
        pnm::parse(b"P6 4294967297 1 255\n\0\0\0", 8),
        Err(PnmError::Header)
    );
}

#[test]
fn cwe_1335_bitmap_bits_are_shifted_within_their_byte() {
    // Seventeen pixels: two whole bytes and one bit of a third. A shift of
    // eight would overflow; a missing one would shift every later row.
    let image = pnm::parse(b"P4 17 1\n\x80\x01\x80", 17).unwrap();
    let black: Vec<usize> = (0..17).filter(|&x| image.data[4 * x] == 0).collect();
    assert_eq!(black, [0, 15, 16]);
    let a = grey(257, 3, 0);
    let mut b = a.clone();
    let last = b.data.len() - 2;
    b.data[last] = 1;
    assert_eq!(compare(&a, &b).unwrap().first_difference, Some((256, 2)));
}

#[test]
fn cwe_369_a_bitmap_without_width_has_no_rows_to_divide_into() {
    // A zero width makes the row stride zero, and splitting by zero panics.
    for header in [&b"P4 0 1\n"[..], b"P4 1 0\n", b"P4 0 0\n"] {
        assert_eq!(pnm::parse(header, 9), Err(PnmError::Size));
    }
    assert!(tolerance_for(gallery_corpus::Format::Jpeg).allows(&Metrics::default()));
    assert!(pnm::parse(b"P4 8 1\n\0", 9).is_ok());
}

#[test]
fn cwe_129_a_short_pixel_buffer_from_a_codec_is_not_indexed() {
    let mut short = grey(4, 4, 0);
    short.data.truncate(5);
    assert_eq!(compare(&short, &grey(4, 4, 0)), Err(CompareError::Buffer));
    let attempt = image_oracle::codec::Attempt::Ok(image_oracle::Decoded {
        image: short,
        damaged: false,
    });
    let reference = Ok(Reference::Image(grey(4, 4, 0)));
    let exact = tolerance_for(gallery_corpus::Format::Gif);
    assert_eq!(
        judge(
            true,
            gallery_corpus::Validity::Known,
            &attempt,
            &reference,
            exact,
            99
        ),
        Verdict::Mismatch
    );
    assert!(compare(&grey(4, 4, 0), &grey(4, 4, 0)).is_ok());
}

#[test]
fn cwe_20_extreme_limits_are_total() {
    let limits = RunLimits {
        max_input_bytes: 0,
        max_pixels: 0,
        prefix_step: 0,
        max_prefixes: usize::MAX,
    };
    let (store, manifest) = one_case();
    let codec = Scripted::new(|_, _| clean(grey(2, 1, 7)));
    let reference = Fixed::new(Err(ReferenceError::Unavailable));
    let report = check_corpus(
        &manifest,
        &store,
        &[&codec],
        &reference,
        &KnownList::default(),
        limits,
    );
    assert_eq!(report.outcomes[0].verdict, Verdict::Inconclusive);
    assert!(!report.passed());
    // A step of 0 means every prefix, not a division or stride by zero.
    for step in [0, usize::MAX] {
        assert_eq!(prefixes(&codec, b"ab", step).verdict, Verdict::Match);
    }
}

#[test]
fn cwe_400_the_known_list_is_bounded() {
    let long = vec![b'#'; MAX_KNOWN_BYTES + 1];
    assert!(KnownList::parse(&long[..MAX_KNOWN_BYTES - 1]).is_ok());
    assert!(KnownList::parse(&long[..MAX_KNOWN_BYTES]).is_ok());
    assert_eq!(KnownList::parse(&long), Err(KnownError::TooLarge));
    let rows = |n: usize| -> String {
        (0..n)
            .map(|i| format!("c{i}\tpixels\tcrash\t-\thttps://x\n"))
            .collect()
    };
    assert_eq!(
        KnownList::parse(rows(MAX_KNOWN_ROWS).as_bytes())
            .unwrap()
            .len(),
        MAX_KNOWN_ROWS
    );
    assert_eq!(
        KnownList::parse(rows(MAX_KNOWN_ROWS + 1).as_bytes()),
        Err(KnownError::TooLarge)
    );
}

#[test]
fn cwe_789_a_declared_size_is_refused_before_allocation() {
    // 2^62 pixels declared over three bytes of data.
    assert_eq!(
        pnm::parse(b"P6 2147483647 2147483647 255\n\0\0\0", 1 << 24),
        Err(PnmError::Size)
    );
    assert_eq!(pnm::parse(b"P5 3 1 255\n\0\0\0", 2), Err(PnmError::Size));
    assert!(pnm::parse(b"P5 2 1 255\n\0\0", 2).is_ok());
    assert_eq!(
        pnm::from_raster(u32::MAX, u32::MAX, 3, &[], u64::MAX),
        Err(PnmError::Length)
    );
}

#[test]
fn cwe_834_comments_and_whitespace_make_progress() {
    let mut header = b"P6".to_vec();
    header.extend(b" #\n".repeat(50_000));
    assert_eq!(pnm::parse(&header, 9), Err(PnmError::Header));
    let endless = b"P6 #".to_vec();
    assert_eq!(pnm::parse(&endless, 9), Err(PnmError::Header));
    let codec = Scripted::new(|_, _| Err(Refusal::new("no")));
    prefixes(&codec, &[0; 100], 3);
    assert_eq!(codec.calls.get(), 1 + 34);
}

#[test]
fn cwe_674_nothing_here_recurses() {
    let header = [
        b"P6".as_slice(),
        &b" #\n".repeat(100_000),
        b"1 1 255\n\0\0\0",
    ]
    .concat();
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || pnm::parse(&header, 1).is_ok())
        .unwrap();
    assert!(worker.join().unwrap());
}

#[test]
fn cwe_252_an_unanswering_reference_is_never_agreement() {
    // A codec that is right in every way, so only the reference can fail it.
    let (store, manifest) = one_case();
    let codec = || {
        Scripted::new(|_, b| {
            if b == b"IN" {
                clean(grey(2, 1, 7))
            } else {
                Err(Refusal::new("cut"))
            }
        })
    };
    let reference = Fixed::new(Err(ReferenceError::Unavailable));
    let report = check_corpus(
        &manifest,
        &store,
        &[&codec()],
        &reference,
        &KnownList::default(),
        RunLimits::default(),
    );
    assert_eq!(report.outcomes[0].verdict, Verdict::Inconclusive);
    assert!(!report.passed());
    let empty = Manifest::parse(b"", &ManifestLimits::default()).unwrap();
    let none = check_corpus(
        &empty,
        &store,
        &[],
        &reference,
        &Default::default(),
        Default::default(),
    );
    assert!(!none.passed());
}

#[test]
fn cwe_252_a_reference_that_calls_a_good_file_damaged_is_not_a_pass() {
    // A reference that always fails answers "damaged". A decoder that refuses
    // everything would then agree with it on every supported case.
    let (store, manifest) = one_case();
    let refuses = Scripted::new(|_, _| Err(Refusal::new("no")));
    let flags = Scripted::new(|_, _| {
        Ok(Decoded {
            image: grey(2, 1, 9),
            damaged: true,
        })
    });
    let reference = Fixed::new(Ok(Reference::Damaged));
    for codec in [&refuses, &flags] {
        let report = check_corpus(
            &manifest,
            &store,
            &[codec],
            &reference,
            &KnownList::default(),
            RunLimits::default(),
        );
        assert_eq!(report.outcomes[0].verdict, Verdict::Inconclusive);
        assert!(!report.passed());
    }
}

#[test]
fn cwe_209_a_codec_message_cannot_carry_file_content_or_control_bytes() {
    // A decoder that puts terminal controls first and the file last.
    let leaky = Scripted::new(|_, b| {
        Err(Refusal::new(&format!(
            "\r\n\u{1b}]0;bad {}{}",
            "x".repeat(200),
            String::from_utf8_lossy(b)
        )))
    });
    let image_oracle::codec::Attempt::Refused(refusal) = attempt(&leaky, b"SECRET") else {
        panic!("expected a refusal");
    };
    // Controls are replaced, and the length is cut before the content.
    assert!(!refusal.message().contains(char::is_control));
    assert!(refusal.message().starts_with("???]0;bad x"));
    assert_eq!(refusal.message().len(), MAX_REFUSAL_BYTES);
    assert!(!refusal.message().contains("SECRET"));
    assert_eq!(
        KnownList::parse(b"SECRET").unwrap_err().to_string(),
        "known list line 1: bad row"
    );
}

#[test]
fn cwe_130_a_raster_that_disagrees_with_its_header_is_refused() {
    let exact = b"P6 1 1 255\n\x01\x02\x03";
    assert!(pnm::parse(exact, 4).is_ok());
    assert_eq!(
        pnm::parse(&exact[..exact.len() - 1], 4),
        Err(PnmError::Length)
    );
    let long = [exact.as_slice(), b"\0"].concat();
    assert_eq!(pnm::parse(&long, 4), Err(PnmError::Length));
}

#[test]
fn cwe_682_means_are_compared_in_integers_without_overflow() {
    let huge = Metrics {
        max: 1,
        sum: u64::MAX,
        samples: u64::MAX,
        first_difference: None,
    };
    // A mean of exactly 1 is over 0.6, even where f64 or u64 would blur it.
    let jpeg = tolerance_for(gallery_corpus::Format::Jpeg);
    assert!(!jpeg.allows(&huge));
    // A mean of a quarter is under it. In 64 bits both sides of the cross
    // multiplication would saturate and compare equal.
    assert!(jpeg.allows(&Metrics {
        sum: 1 << 62,
        ..huge
    }));
}

#[test]
fn cwe_172_a_known_list_that_is_not_utf8_is_refused() {
    let row = b"a\tpixels\tcrash\t-\thttps://x\xC0\xAF";
    assert_eq!(KnownList::parse(row), Err(KnownError::NotUtf8));
    assert!(KnownList::parse(b"a\tpixels\tcrash\t-\thttps://x").is_ok());
}

#[test]
fn cwe_436_two_rows_for_one_check_are_not_merged() {
    let row = "a\tpixels\tcrash\t-\thttps://x\n";
    assert!(KnownList::parse(row.as_bytes()).is_ok());
    let conflicting = format!("{row}a\tpixels\tmismatch\t-\thttps://x\n");
    assert_eq!(
        KnownList::parse(conflicting.as_bytes()),
        Err(KnownError::Duplicate { line: 2 })
    );
}

#[test]
fn cwe_1287_a_pnm_of_another_type_is_not_read_as_colour() {
    // The same bytes with the P6 tag are a picture; as P3 they are refused.
    assert!(pnm::parse(b"P6 1 1 255\n\0\0\0", 1).is_ok());
    assert_eq!(pnm::parse(b"P3 1 1 255\n\0\0\0", 1), Err(PnmError::Magic));
}
