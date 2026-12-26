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
use image_oracle::codec::attempt;
use image_oracle::known::{MAX_KNOWN_BYTES, MAX_KNOWN_ROWS};
use image_oracle::pnm::{self, PnmError};
use image_oracle::relations::prefixes;
use image_oracle::{
    check_corpus, compare, judge, tolerance_for, CompareError, KnownError, KnownList, Metrics,
    Reference, ReferenceError, Refusal, RunLimits, Verdict,
};
use pixel_container::PixelContainer;
use support::{clean, committed, grey, one_case, Fixed, Scripted};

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
    assert_eq!(65536u32.wrapping_mul(65536), 0); // unguarded product
    assert_eq!(
        pnm::parse(b"P6 4294967295 4294967295 255\n", u64::MAX),
        Err(PnmError::Length)
    );
    assert_eq!(
        pnm::parse(b"P6 65536 65536 255\n", 1 << 24),
        Err(PnmError::Size)
    );
    assert_eq!(
        compare(&sized(u32::MAX, u32::MAX), &sized(u32::MAX, u32::MAX)),
        Err(CompareError::Buffer)
    );
}

#[test]
fn cwe_197_a_header_number_over_u32_is_not_truncated() {
    assert_eq!(4_294_967_297u64 as u32, 1);
    assert_eq!(
        pnm::parse(b"P6 4294967297 1 255\n\0\0\0", 8),
        Err(PnmError::Header)
    );
}

#[test]
fn cwe_1335_the_pixel_index_shift_locates_the_last_pixel() {
    let a = grey(257, 3, 0);
    let mut b = a.clone();
    let last = b.data.len() - 2;
    b.data[last] = 1;
    assert_eq!(compare(&a, &b).unwrap().first_difference, Some((256, 2)));
}

#[test]
fn cwe_369_zero_sized_images_divide_nothing() {
    assert_eq!(compare(&sized(0, 0), &sized(0, 0)), Ok(Metrics::default()));
    assert_eq!(compare(&sized(0, 9), &sized(0, 9)), Ok(Metrics::default()));
    let exact = tolerance_for(gallery_corpus::Format::Gif);
    assert!(exact.allows(&Metrics::default()));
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
        judge(true, &attempt, &reference, exact, 99),
        Verdict::Mismatch
    );
}

#[test]
fn cwe_20_extreme_limits_are_total() {
    let limits = RunLimits {
        max_input_bytes: 0,
        max_pixels: 0,
        prefix_step: usize::MAX,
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
    assert_eq!(prefixes(&codec, b"ab", usize::MAX).0, Verdict::Match);
}

#[test]
fn cwe_400_the_known_list_is_bounded() {
    let long = vec![b'#'; MAX_KNOWN_BYTES + 1];
    assert!(KnownList::parse(&long[..MAX_KNOWN_BYTES - 1]).is_ok());
    assert!(KnownList::parse(&long[..MAX_KNOWN_BYTES]).is_ok());
    assert_eq!(KnownList::parse(&long), Err(KnownError::TooLarge));
    let rows = |n: usize| -> String {
        (0..n)
            .map(|i| format!("c{i}\tpixels\tcrash\thttps://x\n"))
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
    assert_eq!(codec.calls.get(), 1 + 34 + 1);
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
    let (store, manifest) = committed();
    let codec = Scripted::new(|_, _| clean(grey(1, 1, 0)));
    let reference = Fixed::new(Err(ReferenceError::Unavailable));
    let report = check_corpus(
        &manifest,
        &store,
        &[&codec],
        &reference,
        &KnownList::default(),
        RunLimits {
            prefix_step: 1000,
            ..RunLimits::default()
        },
    );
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
fn cwe_209_a_codec_message_cannot_carry_file_content_or_control_bytes() {
    let leaky = Scripted::new(|_, b| {
        Err(Refusal::new(&format!(
            "bad {}\r\n\u{1b}]0;{}",
            "x".repeat(200),
            String::from_utf8_lossy(b)
        )))
    });
    let image_oracle::codec::Attempt::Refused(refusal) = attempt(&leaky, b"SECRET") else {
        panic!("expected a refusal");
    };
    assert!(!refusal.message().contains("SECRET"));
    assert!(!refusal.message().contains(char::is_control));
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
    assert!(!tolerance_for(gallery_corpus::Format::Jpeg).allows(&huge));
}

#[test]
fn cwe_172_a_known_list_that_is_not_utf8_is_refused() {
    let row = b"a\tpixels\tcrash\thttps://x\xC0\xAF";
    assert_eq!(KnownList::parse(row), Err(KnownError::NotUtf8));
}

#[test]
fn cwe_436_two_rows_for_one_check_are_not_merged() {
    let row = "a\tpixels\tcrash\thttps://x\n";
    assert!(KnownList::parse(row.as_bytes()).is_ok());
    let conflicting = format!("{row}a\tpixels\tmismatch\thttps://x\n");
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
