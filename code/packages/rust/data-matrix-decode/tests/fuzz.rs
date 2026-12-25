//! Hostile input. Each target is aimed at a weakness class (see the README
//! matrix): no panic, bounded memory, bounded work, and nothing accepted that
//! does not check out.

mod common;

use coding_adventures_test_bootstrap::counting_alloc::{measure, CountingAllocator};
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use common::{encode, print, symbol_from_words, Picture, Print, TABLE};
use data_matrix::SymbolShape;
use data_matrix_decode::{decode_grid, decode_image, DecodeError, GrayImage, Options};
use std::panic::{catch_unwind, AssertUnwindSafe};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Heap bytes (summed over a whole call) that a small input may cause.
const SMALL_BUDGET: u64 = 64 * 1024 * 1024;

fn crash(kind: &str) -> FuzzOutcome {
    FuzzOutcome::Crash {
        kind: kind.into(),
        frames: vec![],
    }
}

fn contained(work: impl FnOnce(), budget: u64) -> FuzzOutcome {
    match catch_unwind(AssertUnwindSafe(|| measure(work))) {
        Err(_) => crash("panic"),
        Ok((_, Some(stats))) if stats.bytes_allocated > budget => FuzzOutcome::Oom,
        Ok((_, Some(_))) => FuzzOutcome::Pass,
        Ok((_, None)) => crash("allocator not installed"),
    }
}

fn campaign(corpus: &[Vec<u8>], iterations: usize, target: impl Fn(&[u8]) -> FuzzOutcome) {
    let options = FuzzOptions {
        max_iterations: iterations,
        seed: 0xDA7A,
        max_input_len: 4096,
        base_energy: 4,
    };
    let report = fuzz_target(corpus, &options, |input, _| target(input));
    assert!(
        report.is_clean(),
        "{} crashes, {} ooms",
        report.crashes.len(),
        report.ooms
    );
}

/// Arbitrary data codewords behind a perfectly valid symbol, so every byte
/// reaches the mode decoder: latches, Base 256 lengths, ECI, shifts.
/// Aimed at CWE-20, CWE-129, CWE-190, CWE-617 and CWE-835.
#[test]
fn codeword_streams() {
    let target = |input: &[u8]| {
        let &(rows, cols, data, ..) = &TABLE[input.len() % 12];
        let grid = symbol_from_words(rows, cols, &input[..input.len().min(data)]);
        let mut result = None;
        let outcome = contained(
            || result = Some(decode_grid(&grid.modules, rows, cols, &Options::default())),
            SMALL_BUDGET,
        );
        match result {
            // At most two output bytes per codeword, plus macro framing.
            Some(Ok(d)) if d.bytes.len() > 2 * data + 9 => crash("output longer than input allows"),
            Some(Err(DecodeError::Uncorrectable | DecodeError::NotDataMatrix)) => {
                crash("a valid symbol was not read")
            }
            _ => outcome,
        }
    };
    let corpus: Vec<Vec<u8>> = vec![
        vec![230, 91, 11, 254, 66],
        vec![231, 44, 108, 59, 226, 126, 1, 104],
        vec![231, 250, 249, 1, 2, 3],
        vec![238, 89, 233, 254],
        vec![239, 1, 1, 30, 2, 254],
        vec![240, 184, 27, 131, 124],
        vec![241, 207, 254, 254, 66],
        vec![233, 0x0F, 1, 1, 232, 236],
        vec![235, 235, 129, 66],
        (0..200).collect(),
    ];
    campaign(&corpus, 6000, target);
    // And plainly random streams, in bulk.
    let mut rng = SplitMix64::new(7);
    for _ in 0..20_000 {
        let len = rng.bounded(60) as usize;
        let words: Vec<u8> = (0..len).map(|_| rng.bounded(256) as u8).collect();
        assert_eq!(target(&words), FuzzOutcome::Pass, "{words:?}");
    }
}

/// Arbitrary grids of arbitrary claimed shape. CWE-20, CWE-1284, CWE-129.
#[test]
fn module_grids() {
    let target = |input: &[u8]| {
        let [a, b, rest @ ..] = input else {
            return FuzzOutcome::Pass;
        };
        let (rows, cols) = if *a & 1 == 0 {
            let t = TABLE[usize::from(*b) % 30];
            (t.0, t.1)
        } else {
            (usize::from(*a), usize::from(*b))
        };
        let modules: Vec<bool> = (0..(rows * cols).min(20_736))
            .map(|i| !rest.is_empty() && rest[(i / 8) % rest.len()] & (1 << (i % 8)) != 0)
            .collect();
        contained(
            || {
                let _ = decode_grid(&modules, rows, cols, &Options::default());
            },
            SMALL_BUDGET,
        )
    };
    let corpus: Vec<Vec<u8>> = (0..30u8)
        .map(|i| {
            let t = TABLE[usize::from(i)];
            let grid = encode(b"FUZZ", common::shape_of(t.0, t.1));
            let mut seed = vec![0, i];
            seed.extend(grid.modules.chunks(8).map(|c| {
                c.iter()
                    .enumerate()
                    .fold(0u8, |byte, (i, &m)| byte | u8::from(m) << i)
            }));
            seed
        })
        .collect();
    campaign(&corpus, 3000, target);
}

/// Four header bytes claim the dimensions; the rest are the pixels. CWE-20,
/// CWE-190, CWE-125.
#[test]
fn arbitrary_bytes_as_images() {
    let target = |input: &[u8]| {
        let [a, b, c, d, pixels @ ..] = input else {
            return FuzzOutcome::Pass;
        };
        let width = usize::from(u16::from_le_bytes([*a, *b]) % 600);
        let height = usize::from(*c);
        let stride = width + usize::from(*d % 8) - usize::from(*d % 8 == 7 && width >= 8) * 14;
        contained(
            || {
                let image = GrayImage {
                    data: pixels,
                    width,
                    height,
                    stride,
                };
                let _ = decode_image(image, &Options::default());
            },
            SMALL_BUDGET,
        )
    };
    let mut rng = SplitMix64::new(3);
    let corpus = vec![
        vec![64, 0, 60, 0],
        [vec![48, 0, 48, 0], vec![0; 2304]].concat(),
        [
            vec![48, 0, 48, 0],
            (0..2304).map(|_| rng.bounded(2) as u8 * 255).collect(),
        ]
        .concat(),
        vec![255, 255, 255, 255],
    ];
    campaign(&corpus, 3000, target);
}

/// Real pictures with rectangles of junk written over them: deep into the
/// locator. Whatever comes out must be the printed message. CWE-1333-style
/// blow-ups, CWE-129, and wrong-read integrity.
#[test]
fn damaged_pictures() {
    let text: &[u8] = b"LOT-7731/A";
    let clean = print(
        &encode(text, SymbolShape::Square),
        Print {
            module: 4.0,
            angle: 17.0,
            ..Print::default()
        },
    );
    let mut rng = SplitMix64::new(0xD00D);
    let mut read = 0;
    for trial in 0..1500 {
        let mut picture = clean.clone();
        for _ in 0..1 + rng.bounded(10) {
            let x = rng.bounded(picture.width as u64) as usize;
            let y = rng.bounded(picture.height as u64) as usize;
            let (w, h) = (1 + rng.bounded(30) as usize, 1 + rng.bounded(30) as usize);
            picture = picture.occlude(x, y, w, h, rng.bounded(256) as u8);
        }
        let mut found = Vec::new();
        let outcome = contained(|| found = picture.decode(), 512 * 1024 * 1024);
        assert_eq!(outcome, FuzzOutcome::Pass, "trial {trial}");
        assert!(found.iter().all(|d| d.bytes == text), "WRONG READ {trial}");
        read += usize::from(!found.is_empty());
    }
    println!("damaged pictures: {read}/1500 read");
    // "No wrong read" says nothing if nothing is read at all. The campaign is
    // seeded and read 716 frames when this floor was set.
    assert!(read >= 500, "the locator reads too little: {read}/1500");
}

/// Hostile frames at the size limit: noise, checkerboards, nested rings (every
/// one a candidate) and a sheet of many real symbols. CWE-400, CWE-770,
/// CWE-407.
#[test]
fn worst_case_frames_stay_bounded() {
    let mut rng = SplitMix64::new(4);
    let (width, height) = (8192usize, 2048usize);
    let frame = |f: &mut dyn FnMut(usize, usize) -> u8| {
        let mut p = Picture::blank(width, height, 255);
        for y in 0..height {
            for x in 0..width {
                p.data[y * width + x] = f(x, y);
            }
        }
        p
    };
    let black = |dark: bool| if dark { 0 } else { 255 };
    let hostile = [
        ("noise", frame(&mut |_, _| rng.bounded(256) as u8)),
        ("checker", frame(&mut |x, y| black((x + y) % 2 == 0))),
        (
            "blocks",
            frame(&mut |x, y| black((x / 14 + y / 14) % 2 == 0)),
        ),
        (
            "boxes",
            frame(&mut |x, y| black(x % 80 >= 8 && y % 80 >= 8 && (x % 80 < 72) && y % 80 < 72)),
        ),
        (
            "rings",
            frame(&mut |x, y| black(x.min(width - x).min(y).min(height - y) % 12 < 6)),
        ),
        (
            "frames",
            frame(&mut |x, y| {
                // Many perfect L finders with clocks and a random middle.
                let (mx, my) = (x % 96 / 6, y % 96 / 6);
                black(match (mx, my) {
                    (12.., _) | (_, 12..) => false,
                    (0, _) | (_, 11) => true,
                    (_, 0) => mx % 2 == 0,
                    (11, _) => my % 2 == 1,
                    _ => (x / 96 * 31 + mx * 7 + my * 13) % 3 == 0,
                })
            }),
        ),
        ("black", Picture::blank(width, height, 0)),
    ];
    for (name, picture) in &hostile {
        let start = std::time::Instant::now();
        let mut result = None;
        let outcome = contained(
            || {
                result = Some(decode_image(picture.image(), &Options::default()));
            },
            2 * 1024 * 1024 * 1024,
        );
        println!("{name}: {:?} {result:?}", start.elapsed());
        assert_eq!(outcome, FuzzOutcome::Pass, "{name}");
        assert!(
            matches!(
                result,
                Some(Err(DecodeError::WorkLimitExceeded)) | Some(Ok(_))
            ),
            "{name}"
        );
        if let Some(Ok(found)) = result {
            assert!(found.is_empty(), "{name} read as data");
        }
    }
}

/// More symbols than one call returns. CWE-770.
#[test]
fn a_sheet_of_symbols_is_capped() {
    let one = print(
        &encode(b"SHEET", SymbolShape::Square),
        Print {
            module: 4.0,
            ..Print::default()
        },
    );
    let mut row = one.clone();
    for _ in 1..20 {
        row = row.beside(&one);
    }
    let found = row.decode();
    assert_eq!(found.len(), data_matrix_decode::MAX_RESULTS);
    assert!(found.iter().all(|d| d.bytes == b"SHEET"));
}

/// Valid symbols with random data modules flipped, from one to most of them,
/// so arbitrary words reach Reed-Solomon (its field division panics on zero).
/// CWE-617, CWE-248 and wrong-read integrity.
#[test]
fn damaged_codewords() {
    let mut rng = SplitMix64::new(0x5EED);
    let text: &[u8] = b"AB";
    for trial in 0..20_000u64 {
        let &(rows, cols, data, ..) = &TABLE[[0, 1, 2, 24, 26][trial as usize % 5]];
        let words: Vec<u8> = text.iter().map(|b| b + 1).collect();
        assert!(words.len() <= data);
        let mut grid = symbol_from_words(rows, cols, &words);
        for _ in 0..1 + rng.bounded((rows * cols / 2) as u64) {
            let r = 1 + rng.bounded(rows as u64 - 2) as usize;
            let c = 1 + rng.bounded(cols as u64 - 2) as usize;
            grid.flip(r, c);
        }
        let got = catch_unwind(AssertUnwindSafe(|| {
            decode_grid(&grid.modules, rows, cols, &Options::default())
        }))
        .expect("no panic");
        if let Ok(found) = got {
            assert_eq!(found.bytes, text, "WRONG READ trial {trial} {rows}x{cols}");
        }
    }
}
