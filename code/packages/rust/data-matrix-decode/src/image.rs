//! # From grey pixels to candidate outlines
//!
//! ```text
//!   grey picture -> binarise -> connected blobs -> convex hull -> 4 corners
//! ```
//!
//! A Data Matrix symbol has a solid "L" along two sides. That L, and every dark
//! module touching it, is one connected blob whose convex hull is (nearly) the
//! symbol's outline. So the finder is found by looking for blobs, then asking
//! each blob's hull where the four corners would be.
//!
//! No floating-point square roots are needed (`core` has none): distances are
//! compared squared, and rotated boxes are built from dot products.

use alloc::vec;
use alloc::vec::Vec;

/// A borrowed 8-bit grayscale picture: `0` is black, `255` is white.
#[derive(Clone, Copy, Debug)]
pub struct GrayImage<'a> {
    /// At least `(height - 1) * stride + width` bytes.
    pub data: &'a [u8],
    /// Pixels per row.
    pub width: usize,
    /// Number of rows.
    pub height: usize,
    /// Bytes per row, `>= width`.
    pub stride: usize,
}

/// A point in image coordinates (x right, y down).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub(crate) fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn minus(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    pub(crate) fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    pub(crate) fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }

    /// Squared length of the segment to `other`.
    pub(crate) fn distance2(self, other: Self) -> f64 {
        let d = self.minus(other);
        d.dot(d)
    }
}

/// Four corners, clockwise on screen.
pub(crate) type Quad = [Point; 4];

/// A black-and-white copy of the picture.
pub(crate) struct Bitmap {
    pub width: usize,
    pub height: usize,
    dark: Vec<bool>,
}

impl Bitmap {
    /// The pixel containing `p`; everything outside the picture is paper.
    pub(crate) fn dark_at(&self, p: Point) -> bool {
        // Written so that NaN fails the test.
        if p.x >= 0.0 && p.y >= 0.0 && p.x < self.width as f64 && p.y < self.height as f64 {
            self.dark[p.y as usize * self.width + p.x as usize]
        } else {
            false
        }
    }
}

/// How a pass decides what is dark.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Threshold {
    /// One level for the whole picture (Otsu's method).
    Global,
    /// Darker than the mean of the surrounding square; the value divides the
    /// longer side to give the square's radius.
    Local(usize),
}

fn row<'a>(image: &GrayImage<'a>, y: usize) -> &'a [u8] {
    &image.data[y * image.stride..y * image.stride + image.width]
}

/// Otsu's threshold: the level that best separates two populations.
fn otsu(image: &GrayImage<'_>) -> u8 {
    let mut histogram = [0u64; 256];
    for y in 0..image.height {
        for &p in row(image, y) {
            histogram[usize::from(p)] += 1;
        }
    }
    let total: u64 = histogram.iter().sum();
    let sum: u64 = histogram.iter().zip(0u64..).map(|(n, v)| n * v).sum();
    let (mut below, mut below_sum) = (0u64, 0u64);
    let (mut best, mut best_level) = (0.0f64, 0u8);
    for level in 0..=255u8 {
        below += histogram[usize::from(level)];
        below_sum += histogram[usize::from(level)] * u64::from(level);
        let above = total - below;
        if below == 0 || above == 0 {
            continue;
        }
        let gap = below_sum as f64 / below as f64 - (sum - below_sum) as f64 / above as f64;
        let score = below as f64 * above as f64 * gap * gap;
        if score > best {
            (best, best_level) = (score, level);
        }
    }
    best_level
}

/// Make the black-and-white copy. Work is proportional to the pixel count:
/// the local mean is kept as running sums, not recomputed per pixel.
pub(crate) fn binarize(image: &GrayImage<'_>, threshold: Threshold) -> Bitmap {
    let (w, h) = (image.width, image.height);
    let mut dark = vec![false; w * h];
    match threshold {
        Threshold::Global => {
            let level = otsu(image);
            for y in 0..h {
                for (x, &p) in row(image, y).iter().enumerate() {
                    dark[y * w + x] = p <= level;
                }
            }
        }
        Threshold::Local(divisor) => {
            let radius = (w.max(h) / divisor).max(7);
            // columns[x] = sum of column x over the rows in the window.
            let mut columns = vec![0u64; w];
            let (mut top, mut bottom) = (0usize, 0usize);
            for y in 0..h {
                while bottom < h && bottom <= y + radius {
                    for (sum, &p) in columns.iter_mut().zip(row(image, bottom)) {
                        *sum += u64::from(p);
                    }
                    bottom += 1;
                }
                while top + radius < y {
                    for (sum, &p) in columns.iter_mut().zip(row(image, top)) {
                        *sum -= u64::from(p);
                    }
                    top += 1;
                }
                let (mut left, mut right, mut sum) = (0usize, 0usize, 0u64);
                for (x, &p) in row(image, y).iter().enumerate() {
                    while right < w && right <= x + radius {
                        sum += columns[right];
                        right += 1;
                    }
                    while left + radius < x {
                        sum -= columns[left];
                        left += 1;
                    }
                    let area = ((right - left) * (bottom - top)) as u64;
                    // Darker than the local mean by a small margin.
                    dark[y * w + x] = (u64::from(p) + 8) * area < sum;
                }
            }
        }
    }
    Bitmap {
        width: w,
        height: h,
        dark,
    }
}

/// A horizontal run of dark pixels, `from..to` on row `y`.
#[derive(Clone, Copy)]
struct Run {
    y: u32,
    from: u32,
    to: u32,
}

/// An 8-connected blob of dark pixels.
pub(crate) struct Blob {
    /// Indices into the run list.
    runs: Vec<u32>,
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Blob {
    pub(crate) fn width(&self) -> u32 {
        self.right - self.left
    }

    pub(crate) fn height(&self) -> u32 {
        self.bottom - self.top
    }

    pub(crate) fn contains(&self, other: &Self) -> bool {
        other.left >= self.left
            && other.right <= self.right
            && other.top >= self.top
            && other.bottom <= self.bottom
    }
}

pub(crate) struct Blobs {
    runs: Vec<Run>,
    pub blobs: Vec<Blob>,
}

/// Union-find root with path halving: a loop, not recursion.
fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

/// Label the blobs. `None` if the picture has more than `max_runs` runs,
/// which only noise does; the caller then gives up on this pass.
pub(crate) fn blobs(bitmap: &Bitmap, max_runs: usize) -> Option<Blobs> {
    let mut runs: Vec<Run> = Vec::new();
    let mut parent: Vec<u32> = Vec::new();
    // Index of the first run of the row just finished.
    let mut current = 0usize;
    for y in 0..bitmap.height {
        let line = &bitmap.dark[y * bitmap.width..(y + 1) * bitmap.width];
        let mut above = current;
        current = runs.len();
        let above_end = current;
        let mut x = 0;
        while x < line.len() {
            if !line[x] {
                x += 1;
                continue;
            }
            let from = x;
            while x < line.len() && line[x] {
                x += 1;
            }
            if runs.len() >= max_runs {
                return None;
            }
            let index = runs.len() as u32;
            runs.push(Run {
                y: y as u32,
                from: from as u32,
                to: x as u32,
            });
            parent.push(index);
            // Join every run on the row above that touches, diagonals too.
            while above < above_end && (runs[above].to as usize) < from {
                above += 1;
            }
            let mut k = above;
            while k < above_end && runs[k].from as usize <= x {
                let a = root(&mut parent, k as u32);
                let b = root(&mut parent, index);
                parent[a.max(b) as usize] = a.min(b);
                k += 1;
            }
        }
    }
    let mut slot = vec![u32::MAX; runs.len()];
    let mut found: Vec<Blob> = Vec::new();
    for (i, &run) in runs.iter().enumerate() {
        let r = root(&mut parent, i as u32) as usize;
        if slot[r] == u32::MAX {
            slot[r] = found.len() as u32;
            found.push(Blob {
                runs: Vec::new(),
                left: run.from,
                top: run.y,
                right: run.to,
                bottom: run.y + 1,
            });
        }
        let blob = &mut found[slot[r] as usize];
        blob.runs.push(i as u32);
        blob.left = blob.left.min(run.from);
        blob.right = blob.right.max(run.to);
        blob.bottom = run.y + 1;
    }
    Some(Blobs { runs, blobs: found })
}

/// Twice the signed area of triangle `o a b`.
fn turn(o: (i64, i64), a: (i64, i64), b: (i64, i64)) -> i64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

impl Blobs {
    /// Convex hull (Andrew's monotone chain) of the pixel corners of the
    /// chosen blobs, clockwise on screen.
    ///
    /// Only the leftmost and rightmost pixel of each row can be on the hull,
    /// so at most four points per row are kept, however much ink there is.
    pub(crate) fn hull(&self, chosen: &[usize], height: usize) -> Vec<Point> {
        let mut extent = vec![(u32::MAX, 0u32); height];
        for &b in chosen {
            for &i in &self.blobs[b].runs {
                let run = self.runs[i as usize];
                let row = &mut extent[run.y as usize];
                *row = (row.0.min(run.from), row.1.max(run.to));
            }
        }
        let mut points: Vec<(i64, i64)> = Vec::new();
        for (y, &(from, to)) in (0i64..).zip(&extent) {
            if from < to {
                let (from, to) = (i64::from(from), i64::from(to));
                points.extend([(from, y), (to, y), (from, y + 1), (to, y + 1)]);
            }
        }
        points.sort_unstable();
        points.dedup();
        if points.len() < 3 {
            return Vec::new();
        }
        let mut hull: Vec<(i64, i64)> = Vec::new();
        for pass in 0..2 {
            let start = hull.len();
            for index in 0..points.len() {
                let p = points[if pass == 0 {
                    index
                } else {
                    points.len() - 1 - index
                }];
                while hull.len() >= start + 2
                    && turn(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0
                {
                    hull.pop();
                }
                hull.push(p);
            }
            hull.pop();
        }
        hull.iter()
            .map(|&(x, y)| Point::new(x as f64, y as f64))
            .collect()
    }
}

/// Squared distance of `p` from the line through `a` and `b`.
fn off_line2(p: Point, a: Point, b: Point) -> f64 {
    let d = b.minus(a);
    let length2 = d.dot(d);
    if length2 == 0.0 {
        return p.distance2(a);
    }
    let c = d.cross(p.minus(a));
    c * c / length2
}

/// Drop hull vertices that lie within `tolerance` of their neighbours' line,
/// least significant first. Turns a pixel staircase back into straight sides.
pub(crate) fn simplify(hull: &[Point], tolerance: f64) -> Vec<Point> {
    let mut polygon = hull.to_vec();
    // Each round removes a set of non-adjacent vertices, so the number of
    // rounds is small; the cap makes that independent of the argument.
    for _ in 0..64 {
        let n = polygon.len();
        if n <= 4 {
            break;
        }
        let mut keep = vec![true; n];
        let mut removed = false;
        for i in 0..n {
            let (before, after) = ((i + n - 1) % n, (i + 1) % n);
            if keep[before]
                && keep[after]
                && off_line2(polygon[i], polygon[before], polygon[after]) <= tolerance * tolerance
            {
                keep[i] = false;
                removed = true;
            }
        }
        if !removed {
            break;
        }
        let mut flags = keep.iter();
        polygon.retain(|_| flags.next().copied().unwrap_or(true));
    }
    polygon
}

/// Most sides a hull keeps for the quadratic rectangle search.
const MAX_SIDES: usize = 128;

/// The smallest rectangle, at any angle, around the hull.
fn smallest_rectangle(hull: &[Point]) -> Option<Quad> {
    let n = hull.len();
    let mut best: Option<(f64, Quad)> = None;
    for i in 0..n {
        let d = hull[(i + 1) % n].minus(hull[i]);
        let length2 = d.dot(d);
        if length2 == 0.0 {
            continue;
        }
        let normal = Point::new(-d.y, d.x);
        let (mut u0, mut u1, mut v0, mut v1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in hull {
            let (u, v) = (p.dot(d), p.dot(normal));
            (u0, u1, v0, v1) = (u0.min(u), u1.max(u), v0.min(v), v1.max(v));
        }
        let area = (u1 - u0) * (v1 - v0) / length2;
        if best.is_none_or(|(a, _)| area < a) {
            let at = |u: f64, v: f64| {
                Point::new(
                    (u * d.x + v * normal.x) / length2,
                    (u * d.y + v * normal.y) / length2,
                )
            };
            best = Some((area, [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)]));
        }
    }
    best.map(|(_, q)| q)
}

/// Where the line through `a b` meets the line through `c d`.
fn meet(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let (r, s) = (b.minus(a), d.minus(c));
    let denominator = r.cross(s);
    // Nearly parallel sides have no useful corner.
    if denominator * denominator < 0.04 * r.dot(r) * s.dot(s) {
        return None;
    }
    let t = c.minus(a).cross(s) / denominator;
    Some(Point::new(a.x + t * r.x, a.y + t * r.y))
}

/// Extend the four longest sides until they meet: the perspective outline.
fn longest_sides(polygon: &[Point]) -> Option<Quad> {
    let n = polygon.len();
    if n < 4 {
        return None;
    }
    let length = |i: usize| polygon[i].distance2(polygon[(i + 1) % n]);
    let mut sides: Vec<usize> = (0..n).collect();
    sides.sort_by(|&a, &b| length(b).total_cmp(&length(a)));
    sides.truncate(4);
    sides.sort_unstable();
    let mut quad = [Point::default(); 4];
    for k in 0..4 {
        let (i, j) = (sides[k], sides[(k + 1) % 4]);
        quad[k] = meet(
            polygon[i],
            polygon[(i + 1) % n],
            polygon[j],
            polygon[(j + 1) % n],
        )?;
    }
    Some(quad)
}

/// Complete parallelograms from the longest pairs of adjacent sides: two of
/// them are the legs of the L, which fixes three corners.
fn from_corners(polygon: &[Point], out: &mut Vec<Quad>) {
    let n = polygon.len();
    if n < 3 {
        return;
    }
    let arms = |i: usize| {
        let (a, b, c) = (polygon[(i + n - 1) % n], polygon[i], polygon[(i + 1) % n]);
        a.distance2(b).min(c.distance2(b))
    };
    let mut corners: Vec<usize> = (0..n).collect();
    corners.sort_by(|&a, &b| arms(b).total_cmp(&arms(a)));
    for &i in corners.iter().take(3) {
        let (a, b, c) = (polygon[(i + n - 1) % n], polygon[i], polygon[(i + 1) % n]);
        let d = Point::new(a.x + c.x - b.x, a.y + c.y - b.y);
        out.push([a, b, c, d]);
    }
}

/// Is the quad convex and clockwise on screen, with sides long enough to hold
/// a symbol?
pub(crate) fn plausible(quad: &Quad) -> bool {
    (0..4).all(|i| {
        let (a, b, c) = (quad[i], quad[(i + 1) % 4], quad[(i + 2) % 4]);
        b.minus(a).cross(c.minus(b)) > 0.0 && a.distance2(b) >= 64.0
    })
}

/// Every outline worth trying for a hull.
pub(crate) fn outlines(hull: &[Point]) -> Vec<Quad> {
    let mut quads = Vec::new();
    if hull.len() < 3 {
        return quads;
    }
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for p in hull {
        (x0, x1, y0, y1) = (x0.min(p.x), x1.max(p.x), y0.min(p.y), y1.max(p.y));
    }
    // Roughly 1% of the blob, but never finer than the pixel staircase.
    let tolerance = ((x1 - x0).max(y1 - y0) / 100.0).max(1.2);
    let fine = simplify(hull, tolerance);
    // The rectangle search is quadratic, so it runs on a hull simplified
    // until it has few sides, whatever shape the blob was.
    let mut coarse = simplify(hull, 1.2);
    let mut slack = 2.4;
    for _ in 0..16 {
        if coarse.len() <= MAX_SIDES {
            break;
        }
        coarse = simplify(&coarse, slack);
        slack *= 2.0;
    }
    coarse.truncate(MAX_SIDES);
    quads.extend(smallest_rectangle(&coarse));
    for factor in [1.0, 2.5] {
        let polygon = simplify(hull, tolerance * factor);
        quads.extend(longest_sides(&polygon));
    }
    from_corners(&fine, &mut quads);
    quads.retain(plausible);
    quads
}
