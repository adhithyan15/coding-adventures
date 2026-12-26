//! E4: `parse_pwg_name` on arbitrary strings, and byte-decoded `Media` through
//! every question that can be asked of it. 100,000 cases each in release, a
//! tenth in debug.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use print_media::{
    parse_pwg_name, Colorants, Hmm, Margins, Media, MediaForm, MediaLength, MediaRequest,
    MediaShape, RectHmm, ResolvedMedia,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = if cfg!(debug_assertions) {
    10_000
} else {
    100_000
};
const MAX_BYTES_PER_CASE: u64 = 4 * 1024;

fn number(input: &mut &[u8]) -> Hmm {
    let mut take = || match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    };
    let kind = take();
    let low = u32::from(take());
    Hmm(match kind % 4 {
        0 => low,
        1 => low << 8 | u32::from(take()),
        2 => Hmm::MAX.0.wrapping_add(low).wrapping_sub(128),
        _ => u32::MAX - low,
    })
}

fn media_case(mut input: &[u8], edge: &mut dyn FnMut(usize)) {
    let choose = |input: &mut &[u8], n: u32| number(input).0 % n;
    let i = &mut input;
    let width = number(i);
    let length = match choose(i, 2) {
        0 => MediaLength::Fixed(number(i)),
        _ => MediaLength::Continuous {
            min: number(i),
            max: number(i),
        },
    };
    let form = match choose(i, 5) {
        0 => MediaForm::Sheet,
        1 => MediaForm::ContinuousRoll,
        2 => MediaForm::DieCutRoll { gap: number(i) },
        3 => MediaForm::MarkedRoll,
        _ => MediaForm::FanFold,
    };
    let shape = match choose(i, 4) {
        0 => MediaShape::Rectangle,
        1 => MediaShape::RoundedRectangle { radius: number(i) },
        2 => MediaShape::Ellipse,
        _ => MediaShape::Outline {
            safe: RectHmm {
                x: number(i),
                y: number(i),
                width: number(i),
                height: number(i),
            },
        },
    };
    let media = Media {
        width,
        length,
        form,
        shape,
        margins: Margins {
            top: number(i),
            right: number(i),
            bottom: number(i),
            left: number(i),
        },
        colorants: Colorants::Black,
        name: None,
    };
    let dpi = number(i).0 as u16;
    assert_eq!(media.width.to_px(dpi).is_err(), dpi == 0);
    let _ = Hmm::from_px(media.width.0, dpi);
    edge(usize::from(media.validate().is_ok()));
    if let Ok(area) = media.safe_area() {
        let printable = media.printable().expect("valid");
        assert!(area.width <= printable.width && area.height <= printable.height);
        edge(2 + usize::from(area.width.0 == 0));
    }
    let resolved = ResolvedMedia {
        media: media.clone(),
        dpi_x: dpi,
        dpi_y: number(i).0 as u16,
        printable_width_px: number(i).0,
        printable_height_px: (choose(i, 2) == 0).then(|| number(i).0),
        min_length_px: number(i).0,
        max_length_px: number(i).0,
        offset_x_px: number(i).0,
        offset_y_px: number(i).0,
    };
    if resolved.validate().is_ok() {
        assert!(media.validate().is_ok());
        assert!(resolved.min_length_px <= resolved.max_length_px);
    }
    let request = MediaRequest::Size {
        width: number(i),
        length: Some(number(i)),
    };
    edge(4 + usize::from(request.matches(&media)));
}

fn campaign(seed: u64, seeds: &[Vec<u8>], target: impl Fn(&[u8], &mut dyn FnMut(usize))) {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed,
        max_input_len: 96,
        base_energy: 10,
    };
    let report = fuzz_target(seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                target(input, &mut |e| coverage.record_edge(e))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["print-media".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > MAX_BYTES_PER_CASE) => {
                FuzzOutcome::Oom
            }
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, CASES);
    assert!(
        report.is_clean(),
        "crashes={} timeouts={} ooms={}",
        report.crashes.len(),
        report.timeouts,
        report.ooms
    );
}

#[test]
fn pwg_names() {
    let seeds = [
        b"iso_a4_210x297mm".to_vec(),
        b"na_letter_8.5x11in".to_vec(),
        b"a_b_100000.999999x0.000001in".to_vec(),
    ];
    campaign(0x9E0D_00E1, &seeds, |input, edge| {
        let text = String::from_utf8_lossy(input);
        match parse_pwg_name(&text) {
            Ok((name, w, l)) => {
                assert_eq!(name.as_str(), text);
                assert!(w <= Hmm::MAX && l <= Hmm::MAX && w.0 > 0 && l.0 > 0);
                edge(1);
            }
            Err(e) => edge(2 + e as usize),
        }
    });
}

#[test]
fn media_from_bytes() {
    let seeds = [vec![0, 100, 0, 0, 0, 100, 0, 0, 0, 0], vec![1; 64]];
    campaign(0x9E0D_00E2, &seeds, media_case);
}
