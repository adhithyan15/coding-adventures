//! RA-P1 to RA-P6 of PRN01, each against the real raster and broken versions.
//! (RA-P7 to RA-P9 belong to rotation and scaling, which are not built.)
//!
//! ## How the mutants work
//!
//! A property is only worth something if a plausible bug fails it. For RA-P1
//! to RA-P4, [`Sheet`] is a second copy of the drawing code with one switch per
//! bug. With [`Bug::None`] it must pass (so the copy is faithful); with a bug
//! switched on, that one changed line must make the named property fail.
//! RA-P5 and RA-P6 use stand-in models instead, not copies of `collect` or of
//! the size check: a hand-written row source and read loop, and separate size
//! arithmetic. The crate itself carries no test switches.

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

// ── The mutable copy of the drawing code ───────────────────────────────────

/// One changed line each.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bug {
    None,
    /// The leftmost dot goes in the least significant bit.
    LsbFirst,
    /// `set` accepts `x == width`, which is a padding bit or the next row.
    SetRightEdgeInclusive,
    /// `fill_rect` writes the whole of its first and last byte.
    FillWholeEndBytes,
    /// `fill_rect` covers one column too many.
    FillRightEdge,
    /// `blit` loses the sign of the offset when finding the source dot.
    BlitSourceSign,
    /// `blit` treats `Mark` as `Replace`.
    MarkReplaces,
    /// The row source stops one row early.
    SourceStopsEarly,
    /// The row source never moves past the first row.
    SourceRepeats,
    /// `collect` reads one row too few, leaving the last row white.
    CollectDropsLastRow,
    /// The page size is multiplied in 32 bits.
    Size32Bit,
    /// `from_rows` accepts data longer than the page.
    LongDataAccepted,
}

/// A page laid out exactly as `Raster` lays it out.
struct Sheet {
    width: u32,
    height: u32,
    stride: usize,
    data: Vec<u8>,
    bug: Bug,
}

impl Sheet {
    fn of(p: &Raster, bug: Bug) -> Self {
        let s = p.spec();
        Sheet {
            width: s.width,
            height: s.height,
            stride: s.row_bytes().unwrap(),
            data: p.as_bytes().to_vec(),
            bug,
        }
    }

    fn locate(&self, x: i64, y: i64) -> Option<(usize, u8)> {
        let limit = i64::from(self.width) + i64::from(self.bug == Bug::SetRightEdgeInclusive);
        if x < 0 || y < 0 || x >= limit || y >= i64::from(self.height) {
            return None;
        }
        let bit = if self.bug == Bug::LsbFirst {
            1 << (x % 8)
        } else {
            0x80 >> (x % 8)
        };
        let index = y as usize * self.stride + x as usize / 8;
        (index < self.data.len()).then_some((index, bit))
    }

    fn paint(&mut self, index: usize, mask: u8, on: bool) {
        if on {
            self.data[index] |= mask;
        } else {
            self.data[index] &= !mask;
        }
    }

    fn set(&mut self, x: i64, y: i64, on: bool) {
        if let Some((i, bit)) = self.locate(x, y) {
            self.paint(i, bit, on);
        }
    }

    fn fill_rect(&mut self, x: i64, y: i64, w: u64, h: u64, on: bool) {
        let clip = |start: i64, len: u64, size: u32| {
            let end = start.saturating_add_unsigned(len);
            (
                start.clamp(0, size.into()) as u32,
                end.clamp(0, size.into()) as u32,
            )
        };
        let (x0, mut x1) = clip(x, w, self.width);
        let (y0, y1) = clip(y, h, self.height);
        if x0 >= x1 {
            return;
        }
        if self.bug == Bug::FillRightEdge {
            x1 = (x1 + 1).min(self.width);
        }
        for row in y0..y1 {
            for byte in (x0 / 8)..=((x1 - 1) / 8) {
                let left = byte * 8;
                let start = x0.saturating_sub(left).min(8) as u8;
                let end = (x1 - left).min(8) as u8;
                let mask = if self.bug == Bug::FillWholeEndBytes {
                    0xFF
                } else {
                    span_mask(start, end)
                };
                self.paint(row as usize * self.stride + byte as usize, mask, on);
            }
        }
    }

    fn blit(&mut self, src: &Sheet, x: i64, y: i64, op: BlitOp) {
        for dy in 0..i64::from(self.height) {
            for dx in 0..i64::from(self.width) {
                let (sx, sy) = if self.bug == Bug::BlitSourceSign {
                    (dx - x.abs(), dy - y.abs())
                } else {
                    (dx - x, dy - y)
                };
                let Some((si, sbit)) = src.locate(sx, sy) else {
                    continue;
                };
                let on = src.data[si] & sbit != 0;
                if on || op == BlitOp::Replace || self.bug == Bug::MarkReplaces {
                    self.set(dx, dy, on);
                }
            }
        }
    }
}

/// [`Sheet`] as a row producer, for RA-P5.
struct SheetRows<'a> {
    sheet: Sheet,
    spec: &'a Raster,
    next: u32,
}

impl RowSource for SheetRows<'_> {
    fn spec(&self) -> RasterSpec {
        self.spec.spec()
    }

    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError> {
        let end = self.sheet.height
            - u32::from(self.sheet.bug == Bug::SourceStopsEarly).min(self.sheet.height);
        if self.next >= end {
            return Ok(false);
        }
        let row = if self.sheet.bug == Bug::SourceRepeats {
            0
        } else {
            self.next as usize
        };
        let start = row * self.sheet.stride;
        out.copy_from_slice(&self.sheet.data[start..start + self.sheet.stride]);
        self.next += 1;
        Ok(true)
    }
}

/// Every dot of a page with one rectangle painted on it, one dot at a time.
fn painted(before: &Raster, x: i64, y: i64, w: u64, h: u64, on: bool) -> Vec<Vec<bool>> {
    let mut want = grid(before);
    for (py, row) in want.iter_mut().enumerate() {
        for (px, dot) in row.iter_mut().enumerate() {
            let (dx, dy) = (px as i128 - i128::from(x), py as i128 - i128::from(y));
            if dx >= 0 && dx < i128::from(w) && dy >= 0 && dy < i128::from(h) {
                *dot = on;
            }
        }
    }
    want
}

/// Reads bytes laid out as `Mono1` back into a grid, padding and all: `None`
/// if the length or a padding bit is wrong.
fn read_back(like: &Raster, data: Vec<u8>) -> Option<Vec<Vec<bool>>> {
    Raster::from_rows(like.spec(), data, L)
        .ok()
        .map(|p| grid(&p))
}

/// `None` runs the real crate; `Some(bug)` runs the copy.
type Subject = Option<Bug>;

fn assert_kills(property: fn(Subject) -> Verdict, bugs: &[Bug]) {
    assert_eq!(property(None), Verdict::Pass, "the crate");
    assert_eq!(
        property(Some(Bug::None)),
        Verdict::Pass,
        "the faithful copy"
    );
    for (n, &bug) in bugs.iter().enumerate() {
        assert_ne!(property(Some(bug)), Verdict::Pass, "mutant {n} survived");
    }
}

/// Coordinates near the page, and now and then at the ends of the type.
fn coordinate(rng: &mut SplitMix64) -> i64 {
    match rng.bounded(24) {
        0 => i64::MIN,
        1 => i64::MAX,
        _ => signed(rng),
    }
}

/// A length near the page, and now and then the largest there is.
fn length(rng: &mut SplitMix64, near: u64) -> u64 {
    match rng.bounded(16) {
        0 => u64::MAX,
        _ => rng.bounded(near),
    }
}

/// Half the time, one of the four coordinates where clipping changes its
/// answer: just off, first, last, just past.
fn near_edge(rng: &mut SplitMix64, size: u32) -> i64 {
    match rng.bounded(8) {
        0 => -1,
        1 => 0,
        2 => i64::from(size) - 1,
        3 => i64::from(size),
        _ => coordinate(rng),
    }
}

// ── RA-P1: get after set; bits are MSB first ────────────────────────────────

fn ra_p1(subject: Subject) -> Verdict {
    check(
        |rng| {
            let (w, h) = size(rng);
            ((w, h), near_edge(rng, w), near_edge(rng, h), rng.next_u64())
        },
        move |&((w, h), x, y, seed)| {
            let before = random_page(w, h, seed);
            let data = match subject {
                None => {
                    let mut p = before.clone();
                    p.set(x, y, ON).unwrap();
                    p.as_bytes().to_vec()
                }
                Some(bug) => {
                    let mut s = Sheet::of(&before, bug);
                    s.set(x, y, true);
                    s.data
                }
            };
            read_back(&before, data) == Some(painted(&before, x, y, 1, 1, true))
        },
    )
}

#[test]
fn ra_p1_set_then_get() {
    assert_kills(ra_p1, &[Bug::LsbFirst, Bug::SetRightEdgeInclusive]);
}

/// The packing itself, which a grid read back through the same code could not
/// see: dot 0 is bit 7.
#[test]
fn ra_p1_the_leftmost_dot_is_the_top_bit() {
    for x in 0..11u32 {
        let mut p = page(11, 1);
        p.set(x.into(), 0, ON).unwrap();
        let mut want = [0u8; 2];
        want[x as usize / 8] = 0x80 >> (x % 8);
        assert_eq!(p.as_bytes(), want);
        assert_eq!(p.get(x, 0), Some(ON));
    }
}

// ── RA-P2, RA-P3: fill_rect equals the loop and keeps padding clear ─────────

fn fill_property(subject: Subject, operations: usize) -> Verdict {
    check(
        move |rng| {
            let shape = size(rng);
            let ops: Vec<_> = (0..operations)
                .map(|_| {
                    (
                        coordinate(rng),
                        coordinate(rng),
                        length(rng, 30),
                        length(rng, 8),
                        rng.bounded(2) == 0,
                    )
                })
                .collect();
            (shape, ops, rng.next_u64())
        },
        move |((w, h), ops, seed)| {
            let mut p = random_page(*w, *h, *seed);
            ops.iter().all(|&(x, y, rw, rh, on)| {
                let data = match subject {
                    None => {
                        let mut next = p.clone();
                        next.fill_rect(x, y, rw, rh, Pixel::Mono(on)).unwrap();
                        next.as_bytes().to_vec()
                    }
                    Some(bug) => {
                        let mut s = Sheet::of(&p, bug);
                        s.fill_rect(x, y, rw, rh, on);
                        s.data
                    }
                };
                // `read_back` fails if any padding bit is set (RA-P2).
                if read_back(&p, data.clone()) != Some(painted(&p, x, y, rw, rh, on)) {
                    return false;
                }
                p = Raster::from_rows(p.spec(), data, L).unwrap();
                true
            })
        },
    )
}

fn ra_p2(subject: Subject) -> Verdict {
    fill_property(subject, 8)
}

fn ra_p3(subject: Subject) -> Verdict {
    fill_property(subject, 1)
}

/// RA-P2: padding stays clear after any sequence of operations.
#[test]
fn ra_p2_padding_survives_any_sequence() {
    assert_kills(ra_p2, &[Bug::FillWholeEndBytes]);
}

/// RA-P3: one `fill_rect` equals the per-dot loop.
#[test]
fn ra_p3_fill_matches_the_reference() {
    assert_kills(ra_p3, &[Bug::FillRightEdge]);
}

// ── RA-P4: blit equals the loop for any offset and both operations ──────────

fn ra_p4(subject: Subject) -> Verdict {
    check(
        |rng| {
            (
                (size(rng), size(rng)),
                (coordinate(rng).max(-1 << 40), coordinate(rng).max(-1 << 40)),
                (rng.bounded(2) == 0, rng.next_u64()),
            )
        },
        move |&(((w, h), (sw, sh)), (x, y), (mark, seed))| {
            let op = if mark { BlitOp::Mark } else { BlitOp::Replace };
            let before = random_page(w, h, seed);
            let src = random_page(sw, sh, seed ^ 1);
            let from = grid(&src);
            let mut want = grid(&before);
            for (py, row) in want.iter_mut().enumerate() {
                for (px, dot) in row.iter_mut().enumerate() {
                    let (sx, sy) = (px as i128 - i128::from(x), py as i128 - i128::from(y));
                    if sx >= 0 && sy >= 0 && sx < i128::from(sw) && sy < i128::from(sh) {
                        let s = from[sy as usize][sx as usize];
                        *dot = if mark { *dot || s } else { s };
                    }
                }
            }
            let data = match subject {
                None => {
                    let mut p = before.clone();
                    p.blit(&src, x, y, op).unwrap();
                    p.as_bytes().to_vec()
                }
                Some(bug) => {
                    // The copy does plain subtraction, so it is fed offsets
                    // that cannot overflow it.
                    let (x, y) = (x.min(1 << 40), y.min(1 << 40));
                    let mut p = Sheet::of(&before, bug);
                    p.blit(&Sheet::of(&src, bug), x, y, op);
                    p.data
                }
            };
            read_back(&before, data) == Some(want)
        },
    )
}

#[test]
fn ra_p4_blit_matches_the_reference() {
    assert_kills(ra_p4, &[Bug::BlitSourceSign, Bug::MarkReplaces]);
}

// ── RA-P5: collect(rows) is the identity ────────────────────────────────────

fn ra_p5(subject: Subject) -> Verdict {
    check(
        |rng| (size(rng), rng.next_u64()),
        move |&((w, h), seed)| {
            let p = random_page(w, h, seed);
            let got = match subject {
                None => collect(&mut p.rows(), L).ok(),
                Some(Bug::CollectDropsLastRow) => {
                    let mut source = p.rows();
                    let stride = p.spec().row_bytes().unwrap();
                    let mut data = vec![0; p.as_bytes().len()];
                    for y in 0..(h as usize).saturating_sub(1) {
                        source
                            .next_row(&mut data[y * stride..(y + 1) * stride])
                            .unwrap();
                    }
                    Raster::from_rows(p.spec(), data, L).ok()
                }
                Some(bug) => {
                    let mut source = SheetRows {
                        sheet: Sheet::of(&p, bug),
                        spec: &p,
                        next: 0,
                    };
                    collect(&mut source, L).ok()
                }
            };
            got.as_ref() == Some(&p)
        },
    )
}

#[test]
fn ra_p5_rows_round_trip() {
    assert_kills(
        ra_p5,
        &[
            Bug::SourceStopsEarly,
            Bug::SourceRepeats,
            Bug::CollectDropsLastRow,
        ],
    );
}

// ── RA-P6: every constructor errs or has exactly stride * height bytes ──────

/// Limits that let any width and height through, so that only the byte count
/// stands between a huge request and the allocator. (Under the default limits
/// the product is at most 2^26 and no multiplication could wrap.)
const OPEN: RasterLimits = RasterLimits {
    max_width: u32::MAX,
    max_height: u32::MAX,
    max_bytes: 1 << 20,
};

fn ra_p6(subject: Subject) -> Verdict {
    check(
        |rng| {
            let mut pick =
                || [0, 1, 7, 9, 4096, 65_536, 1 << 19, u32::MAX][rng.bounded(8) as usize];
            ((pick(), pick()), rng.bounded(3))
        },
        move |&((w, h), extra)| {
            let exact = u128::from(w.div_ceil(8)) * u128::from(h);
            // Data of the exact length when it is small, and a little more.
            let data = vec![0; exact.min(1 << 20) as usize + extra as usize];
            let spec = RasterSpec::mono(w, h, 300);
            let lengths = match subject {
                None => [
                    Raster::new(spec, OPEN).ok().map(|p| p.as_bytes().len()),
                    Raster::from_rows(spec, data, OPEN)
                        .ok()
                        .map(|p| p.as_bytes().len()),
                ],
                Some(bug) => {
                    let total = if bug == Bug::Size32Bit {
                        w.div_ceil(8).wrapping_mul(h) as usize
                    } else {
                        usize::try_from(exact).unwrap_or(usize::MAX)
                    };
                    let fits = total <= OPEN.max_bytes;
                    let taken = if bug == Bug::LongDataAccepted {
                        data.len() >= total
                    } else {
                        data.len() == total
                    };
                    [fits.then_some(total), (fits && taken).then_some(data.len())]
                }
            };
            lengths.iter().flatten().all(|&n| n as u128 == exact)
        },
    )
}

#[test]
fn ra_p6_sizes_are_checked() {
    assert_kills(ra_p6, &[Bug::Size32Bit, Bug::LongDataAccepted]);
}
