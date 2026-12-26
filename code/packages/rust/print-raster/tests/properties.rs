//! RA-P1 to RA-P6 of PRN01, each against the real raster and a broken version.
//! (RA-P7 to RA-P9 belong to rotation and scaling, which are not built.)

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use print_raster::*;

const SEED: u64 = 0x0D10_0001;
const L: RasterLimits = RasterLimits::DEFAULT;
const ON: Pixel = Pixel::Mono(true);

fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: 1_000,
        max_retries: 100,
        max_shrink_steps: 50,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

fn signed(rng: &mut SplitMix64) -> i64 {
    rng.bounded(48) as i64 - 16
}

fn size(rng: &mut SplitMix64) -> (u32, u32) {
    (rng.bounded(21) as u32, rng.bounded(6) as u32)
}

fn page(w: u32, h: u32) -> Raster {
    Raster::new(RasterSpec::mono(w, h, 300), L).unwrap()
}

fn random_page(w: u32, h: u32, seed: u64) -> Raster {
    let mut rng = SplitMix64::new(seed);
    let mut p = page(w, h);
    for y in 0..h {
        for x in 0..w {
            p.set(x.into(), y.into(), Pixel::Mono(rng.bounded(2) == 0))
                .unwrap();
        }
    }
    p
}

/// The reference: a page as a grid of booleans.
fn grid(p: &Raster) -> Vec<Vec<bool>> {
    let s = p.spec();
    (0..s.height)
        .map(|y| (0..s.width).map(|x| p.get(x, y) == Some(ON)).collect())
        .collect()
}

fn padding_clear(p: &Raster) -> bool {
    let s = p.spec();
    s.width.is_multiple_of(8)
        || (0..s.height).all(|y| {
            let last = *p.row(y).unwrap().last().unwrap_or(&0);
            last & (0xFF >> (s.width % 8)) == 0
        })
}

// ── RA-P1: get after set; bits are MSB first ────────────────────────────────

fn ra_p1(set: fn(&mut Raster, i64, i64)) -> Verdict {
    check(
        |rng| (size(rng), signed(rng), signed(rng)),
        move |&((w, h), x, y)| {
            let mut p = page(w, h);
            set(&mut p, x, y);
            let on_page = x >= 0 && y >= 0 && x < i64::from(w) && y < i64::from(h);
            let marked: u32 = p.as_bytes().iter().map(|b| b.count_ones()).sum();
            marked == u32::from(on_page)
                && (!on_page || p.row(y as u32).unwrap()[x as usize / 8] == 0x80 >> (x % 8))
        },
    )
}

#[test]
fn ra_p1_set_then_get() {
    assert_eq!(ra_p1(|p, x, y| p.set(x, y, ON).unwrap()), Verdict::Pass);
    // Mutant: packs the leftmost dot in the least significant bit.
    assert_ne!(
        ra_p1(|p, x, y| {
            let mirrored = x - x.rem_euclid(8) + 7 - x.rem_euclid(8);
            if x >= 0 && x < i64::from(p.spec().width) {
                p.set(mirrored, y, ON).unwrap();
            }
        }),
        Verdict::Pass
    );
}

// ── RA-P2, RA-P3: fill_rect equals the loop and keeps padding clear ─────────

type Fill = fn(&mut Raster, i64, i64, u64, u64, bool);

fn ra_p2_p3(fill: Fill) -> Verdict {
    check(
        |rng| {
            (
                size(rng),
                (signed(rng), signed(rng)),
                (rng.bounded(30), rng.bounded(8)),
                (rng.bounded(2) == 0, rng.next_u64()),
            )
        },
        move |&((w, h), (x, y), (rw, rh), (on, seed))| {
            let mut p = random_page(w, h, seed);
            let mut want = grid(&p);
            for (py, row) in want.iter_mut().enumerate() {
                for (px, dot) in row.iter_mut().enumerate() {
                    let (px, py) = (px as i64, py as i64);
                    if px >= x && px < x + rw as i64 && py >= y && py < y + rh as i64 {
                        *dot = on;
                    }
                }
            }
            fill(&mut p, x, y, rw, rh, on);
            grid(&p) == want && padding_clear(&p)
        },
    )
}

#[test]
fn ra_p2_p3_fill_matches_the_reference() {
    let real: Fill = |p, x, y, w, h, on| p.fill_rect(x, y, w, h, Pixel::Mono(on)).unwrap();
    assert_eq!(ra_p2_p3(real), Verdict::Pass);
    // RA-P3 mutant: off by one on the right edge.
    let wide: Fill = |p, x, y, w, h, on| p.fill_rect(x, y, w + 1, h, Pixel::Mono(on)).unwrap();
    assert_ne!(ra_p2_p3(wide), Verdict::Pass);
    // RA-P2 mutant: writes whole bytes at both ends.
    let bytes: Fill = |p, x, y, w, h, on| {
        if w > 0 {
            let start = x.div_euclid(8) * 8;
            let end = (x + w as i64 + 7).div_euclid(8) * 8;
            p.fill_rect(start, y, (end - start) as u64, h, Pixel::Mono(on))
                .unwrap();
        }
    };
    assert_ne!(ra_p2_p3(bytes), Verdict::Pass);
}

// ── RA-P4: blit equals the loop for any offset and both operations ──────────

type Blit = fn(&mut Raster, &Raster, i64, i64, BlitOp);

fn ra_p4(blit: Blit) -> Verdict {
    check(
        |rng| {
            (
                (size(rng), size(rng)),
                (signed(rng), signed(rng)),
                (rng.bounded(2) == 0, rng.next_u64()),
            )
        },
        move |&(((w, h), (sw, sh)), (x, y), (mark, seed))| {
            let op = if mark { BlitOp::Mark } else { BlitOp::Replace };
            let mut p = random_page(w, h, seed);
            let src = random_page(sw, sh, seed ^ 1);
            let from = grid(&src);
            let mut want = grid(&p);
            for (py, row) in want.iter_mut().enumerate() {
                for (px, dot) in row.iter_mut().enumerate() {
                    let (sx, sy) = (px as i64 - x, py as i64 - y);
                    if sx >= 0 && sy >= 0 && sx < i64::from(sw) && sy < i64::from(sh) {
                        let s = from[sy as usize][sx as usize];
                        *dot = if mark { *dot || s } else { s };
                    }
                }
            }
            blit(&mut p, &src, x, y, op);
            grid(&p) == want && padding_clear(&p)
        },
    )
}

#[test]
fn ra_p4_blit_matches_the_reference() {
    assert_eq!(
        ra_p4(|p, s, x, y, op| p.blit(s, x, y, op).unwrap()),
        Verdict::Pass
    );
    // Mutant: wrong sign for a negative offset.
    assert_ne!(
        ra_p4(|p, s, x, y, op| p.blit(s, x.abs(), y, op).unwrap()),
        Verdict::Pass
    );
}

// ── RA-P5: collect(rows) is the identity ────────────────────────────────────

fn ra_p5(collect_with: fn(&Raster) -> Option<Raster>) -> Verdict {
    check(
        |rng| (size(rng), rng.next_u64()),
        move |&((w, h), seed)| {
            let p = random_page(w, h, seed);
            collect_with(&p).as_ref() == Some(&p)
        },
    )
}

#[test]
fn ra_p5_rows_round_trip() {
    assert_eq!(ra_p5(|p| collect(&mut p.rows(), L).ok()), Verdict::Pass);
    // Mutant: the last row is dropped.
    assert_ne!(
        ra_p5(|p| {
            let mut out = Raster::new(p.spec(), L).ok()?;
            let h = p.spec().height.saturating_sub(1);
            let mut short = Raster::new(RasterSpec::mono(p.spec().width, h, 300), L).ok()?;
            short.blit(p, 0, 0, BlitOp::Replace).ok()?;
            out.blit(&short, 0, 0, BlitOp::Replace).ok()?;
            Some(out)
        }),
        Verdict::Pass
    );
}

// ── RA-P6: every constructor errs or has exactly stride * height bytes ──────

fn ra_p6(length: fn(u32, u32) -> Option<usize>) -> Verdict {
    check(
        |rng| {
            let mut pick =
                || [0, 1, 7, 9, 4096, 65_536, 1 << 29, u32::MAX][rng.bounded(8) as usize];
            (pick(), pick())
        },
        move |&(w, h)| {
            length(w, h).is_none_or(|n| n as u128 == u128::from(w.div_ceil(8)) * u128::from(h))
        },
    )
}

#[test]
fn ra_p6_sizes_are_checked() {
    assert_eq!(
        ra_p6(|w, h| {
            Raster::new(RasterSpec::mono(w, h, 300), L)
                .ok()
                .map(|p| p.as_bytes().len())
        }),
        Verdict::Pass
    );
    // Mutant: multiplies in 32 bits, which wraps.
    assert_ne!(
        ra_p6(|w, h| Some(w.div_ceil(8).wrapping_mul(h) as usize)),
        Verdict::Pass
    );
}
