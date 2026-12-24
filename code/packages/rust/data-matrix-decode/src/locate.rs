//! # Fitting a symbol into an outline
//!
//! Four image corners and a symbol size fix a **projective transform** from
//! module coordinates to pixels, which covers position, scale, rotation, skew
//! and the keystone of a tilted camera:
//!
//! ```text
//!   (0,0) ---- (cols,0)            q0 --------- q1
//!     |            |        ->      \            \
//!   (0,rows) - (cols,rows)           q3 ----------- q2
//! ```
//!
//! The frame modules are known in advance, so an outline, size and orientation
//! can be scored by how many of them come out as expected. A wrong module count
//! puts the clock tracks out of step and scores about half.

use crate::image::{Bitmap, Point, Quad};
use crate::symbol::{Size, SIZES};
use alloc::vec::Vec;

/// Work one call may still do.
pub(crate) struct Budget {
    pub samples: u64,
    pub decodes: u32,
}

impl Budget {
    fn spend(&mut self, samples: u64) -> bool {
        let enough = self.samples >= samples;
        self.samples = self.samples.saturating_sub(samples);
        enough
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.samples == 0 || self.decodes == 0
    }
}

/// Projective map from the unit square onto a quad (Heckbert's closed form).
#[derive(Clone, Copy)]
pub(crate) struct Transform {
    m: [f64; 8],
    cols: f64,
    rows: f64,
}

impl Transform {
    pub(crate) fn new(q: &Quad, size: &Size) -> Option<Self> {
        let [p0, p1, p2, p3] = *q;
        let (dx1, dy1) = (p1.x - p2.x, p1.y - p2.y);
        let (dx2, dy2) = (p3.x - p2.x, p3.y - p2.y);
        let (sx, sy) = (p0.x - p1.x + p2.x - p3.x, p0.y - p1.y + p2.y - p3.y);
        let denominator = dx1 * dy2 - dx2 * dy1;
        if denominator == 0.0 {
            return None;
        }
        let g = (sx * dy2 - dx2 * sy) / denominator;
        let h = (dx1 * sy - sx * dy1) / denominator;
        Some(Self {
            m: [
                p1.x - p0.x + g * p1.x,
                p3.x - p0.x + h * p3.x,
                p0.x,
                p1.y - p0.y + g * p1.y,
                p3.y - p0.y + h * p3.y,
                p0.y,
                g,
                h,
            ],
            cols: size.cols as f64,
            rows: size.rows as f64,
        })
    }

    /// The pixel at module coordinates `(col, row)`; `(0.5, 0.5)` is the
    /// middle of the first module.
    pub(crate) fn at(&self, col: f64, row: f64) -> Point {
        let (s, t) = (col / self.cols, row / self.rows);
        let [a, b, c, d, e, f, g, h] = self.m;
        let w = g * s + h * t + 1.0;
        Point::new((a * s + b * t + c) / w, (d * s + e * t + f) / w)
    }
}

/// Offsets, in modules, of the samples taken within one module.
const SPOTS: [(f64, f64); 5] = [
    (0.5, 0.5),
    (0.28, 0.28),
    (0.72, 0.28),
    (0.28, 0.72),
    (0.72, 0.72),
];

/// How many of the five samples of a module are dark.
fn votes(bitmap: &Bitmap, t: &Transform, row: usize, col: usize) -> u32 {
    SPOTS
        .iter()
        .map(|&(x, y)| u32::from(bitmap.dark_at(t.at(col as f64 + x, row as f64 + y))))
        .sum()
}

/// One way of laying a symbol into an outline.
#[derive(Clone, Copy)]
pub(crate) struct Fit {
    pub quad: Quad,
    pub size: &'static Size,
    pub mirrored: bool,
    /// Share of frame samples that agree, in thousandths.
    pub score: u32,
}

/// Cheap first look: one sample per frame module, giving up early when the
/// first few already disagree.
fn coarse(bitmap: &Bitmap, t: &Transform, size: &Size, budget: &mut Budget) -> Option<u32> {
    // The top clock and the right clock tell sizes apart, so look there first.
    let clocks = (0..size.cols)
        .step_by(1)
        .map(|c| (0, c))
        .chain((1..size.rows - 1).map(|r| (r, size.cols - 1)));
    let rest = (0..size.rows)
        .flat_map(|r| (0..size.cols).map(move |c| (r, c)))
        .filter(|&(r, c)| r != 0 && !(c == size.cols - 1 && r != size.rows - 1));
    let (mut seen, mut good) = (0u32, 0u32);
    for (r, c) in clocks.chain(rest) {
        let Some(expected) = size.frame(r, c) else {
            continue;
        };
        if !budget.spend(1) {
            return None;
        }
        let dark = bitmap.dark_at(t.at(c as f64 + 0.5, r as f64 + 0.5));
        seen += 1;
        good += u32::from(dark == expected);
        if seen == 24 && good < 18 {
            return None;
        }
    }
    Some(good * 1000 / seen.max(1))
}

/// The careful score: five samples per frame module.
fn fine(
    bitmap: &Bitmap,
    quad: &Quad,
    size: &Size,
    frame: &[(usize, usize, bool)],
    budget: &mut Budget,
) -> u32 {
    let Some(t) = Transform::new(quad, size) else {
        return 0;
    };
    if !budget.spend(frame.len() as u64 * 5) {
        return 0;
    }
    let good: u32 = frame
        .iter()
        .map(|&(r, c, dark)| {
            let v = votes(bitmap, &t, r, c);
            if dark {
                v
            } else {
                5 - v
            }
        })
        .sum();
    good * 1000 / (frame.len().max(1) as u32 * 5)
}

/// Minimum coarse score, in thousandths, for an outline to be refined.
const COARSE_ACCEPT: u32 = 750;
/// Fits kept per outline for refinement.
const KEEP: usize = 3;

/// Try every size and orientation in one outline; return the best few.
pub(crate) fn candidates(
    bitmap: &Bitmap,
    quad: &Quad,
    mirrored_too: bool,
    budget: &mut Budget,
    best: &mut Vec<Fit>,
) {
    let mut found: Vec<Fit> = Vec::new();
    let orientations = if mirrored_too { 8 } else { 4 };
    for o in 0..orientations {
        let mirrored = o >= 4;
        // Start at corner `o % 4` and walk clockwise, or anticlockwise for a
        // mirror image.
        let mut q = [Point::default(); 4];
        for (i, corner) in q.iter_mut().enumerate() {
            let step = if mirrored { 4 - i } else { i };
            *corner = quad[(o + step) % 4];
        }
        let width = q[0].distance2(q[1]) + q[3].distance2(q[2]);
        let height = q[0].distance2(q[3]) + q[1].distance2(q[2]);
        for size in &SIZES {
            // Modules must be about square and at least two pixels across.
            let (c2, r2) = (
                (size.cols * size.cols) as f64,
                (size.rows * size.rows) as f64,
            );
            let shape = (width / c2) / (height / r2);
            if !(0.45..=2.2).contains(&shape) || width < 8.0 * c2 || height < 8.0 * r2 {
                continue;
            }
            let Some(t) = Transform::new(&q, size) else {
                continue;
            };
            if let Some(score) = coarse(bitmap, &t, size, budget) {
                if score >= COARSE_ACCEPT {
                    found.push(Fit {
                        quad: q,
                        size,
                        mirrored,
                        score,
                    });
                }
            }
        }
    }
    found.sort_by_key(|f| core::cmp::Reverse(f.score));
    found.truncate(KEEP);
    best.extend(found);
}

/// Nudge each corner while the frame agreement improves, in steps of half,
/// quarter and an eighth of a module.
pub(crate) fn refine(bitmap: &Bitmap, fit: &mut Fit, budget: &mut Budget) {
    let frame = fit.size.frame_modules();
    fit.score = fine(bitmap, &fit.quad, fit.size, &frame, budget);
    let module2 = fit.quad[0].distance2(fit.quad[1]) / (fit.size.cols * fit.size.cols) as f64;
    // A module's side without a square root: a few Newton steps suffice.
    let mut module = module2.max(1.0);
    for _ in 0..24 {
        module = 0.5 * (module + module2.max(1.0) / module);
    }
    for divisor in [2.0, 4.0, 8.0] {
        let step = module / divisor;
        // Bounded passes: each must improve the score to earn another.
        for _ in 0..4 {
            let mut improved = false;
            for corner in 0..4 {
                for (dx, dy) in [(step, 0.0), (-step, 0.0), (0.0, step), (0.0, -step)] {
                    if fit.score == 1000 {
                        return;
                    }
                    let mut quad = fit.quad;
                    quad[corner].x += dx;
                    quad[corner].y += dy;
                    let score = fine(bitmap, &quad, fit.size, &frame, budget);
                    if score > fit.score {
                        (fit.quad, fit.score, improved) = (quad, score, true);
                    }
                }
            }
            if !improved {
                break;
            }
        }
    }
}

/// Is the ring just outside the symbol paper?
pub(crate) fn quiet_zone(bitmap: &Bitmap, fit: &Fit, budget: &mut Budget) -> bool {
    let Some(t) = Transform::new(&fit.quad, fit.size) else {
        return false;
    };
    let (cols, rows) = (fit.size.cols, fit.size.rows);
    let (w, h) = (cols as f64, rows as f64);
    const OUT: f64 = 0.7;
    let top_bottom = (0..cols).flat_map(|c| {
        let x = c as f64 + 0.5;
        [(x, -OUT), (x, h + OUT)]
    });
    let sides = (0..rows).flat_map(|r| {
        let y = r as f64 + 0.5;
        [(-OUT, y), (w + OUT, y)]
    });
    let total = 2 * (cols + rows);
    if !budget.spend(total as u64) {
        return false;
    }
    let dark = top_bottom
        .chain(sides)
        .filter(|&(x, y)| bitmap.dark_at(t.at(x, y)))
        .count();
    dark * 5 <= total
}

/// Read every module of the fitted symbol.
pub(crate) fn sample(bitmap: &Bitmap, fit: &Fit, budget: &mut Budget) -> Option<Vec<bool>> {
    let t = Transform::new(&fit.quad, fit.size)?;
    let (rows, cols) = (fit.size.rows, fit.size.cols);
    if !budget.spend((rows * cols * 5) as u64) {
        return None;
    }
    Some(
        (0..rows * cols)
            .map(|i| votes(bitmap, &t, i / cols, i % cols) >= 3)
            .collect(),
    )
}
