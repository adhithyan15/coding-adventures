// # upsample.rs — putting subsampled chroma back to full size
//
// A 4:2:0 file stores one Cb and one Cr sample for every 2x2 pixels. To make
// RGB pixels we need a chroma value at each pixel again. Repeating each
// sample would work but leaves blocky colour edges; libjpeg instead uses a
// "triangle filter", and browsers show what libjpeg shows, so we use the same
// filter with the same integer rounding.
//
// A chroma sample sits *between* two pixels. Each of those pixels is three
// quarters of the way towards its own sample and one quarter towards the
// neighbour on its side:
//
// ```text
//   samples:        a               b               c
//   pixels:     p0      p1      p2      p3      p4      p5
//   p2 = (3b + a) / 4          p3 = (3b + c) / 4
// ```
//
// The rounding constants alternate (+1/+2, +8/+7) so that halves do not all
// round the same way. At the edges there is no neighbour, so the sample
// stands in for it.

/// One decoded component plane, and how it relates to the image.
pub(crate) struct Plane<'a> {
    /// The samples, `stride` to a row, padded to whole blocks.
    pub(crate) samples: &'a [u8],
    pub(crate) stride: usize,
    /// Columns that hold image content: `ceil(image_width / h)`.
    pub(crate) width: usize,
    /// Rows that hold image content: `ceil(image_height / v)`.
    pub(crate) height: usize,
    /// Pixels per sample horizontally, 1 to 4.
    pub(crate) h: usize,
    /// Pixels per sample vertically, 1 to 4.
    pub(crate) v: usize,
}

impl Plane<'_> {
    fn row(&self, y: usize) -> &[u8] {
        &self.samples[y * self.stride..][..self.width]
    }

    /// Fill `out` with the full-resolution samples of image row `y`.
    ///
    /// `out` is as long as the image is wide.
    pub(crate) fn expand_row(&self, y: usize, out: &mut [u8]) {
        let near_y = y / self.v;
        let near = self.row(near_y);
        // libjpeg filters only the 2:1 ratios, and repeats rather than
        // filters planes of one or two columns. Everything else is repeated.
        let filtered = match (self.h, self.v) {
            (2, 1 | 2) => self.width > 2,
            (1, 2) => true,
            _ => false,
        };
        if !filtered {
            for (x, o) in out.iter_mut().enumerate() {
                *o = near[x / self.h];
            }
            return;
        }

        // The other row this pixel leans towards: above for the top half of
        // a sample, below for the bottom half.
        let below = y % 2 == 1;
        let far_y = match (self.v, below) {
            (1, _) => near_y,
            (_, false) => near_y.saturating_sub(1),
            (_, true) => (near_y + 1).min(self.height - 1),
        };
        let far = self.row(far_y);

        if self.h == 1 {
            // 4:4:0: filter vertically only.
            let bias = if below { 2 } else { 1 };
            for (x, o) in out.iter_mut().enumerate() {
                *o = ((3 * u16::from(near[x]) + u16::from(far[x]) + bias) >> 2) as u8;
            }
            return;
        }

        // Horizontal filtering, over single samples (4:2:2) or over columns
        // already weighted 3:1 vertically (4:2:0).
        let (bias_left, bias_right, shift) = if self.v == 1 { (1, 2, 2) } else { (8, 7, 4) };
        let column = |i: usize| {
            if self.v == 1 {
                u16::from(near[i])
            } else {
                3 * u16::from(near[i]) + u16::from(far[i])
            }
        };
        for (x, o) in out.iter_mut().enumerate() {
            let i = x / 2;
            let (neighbour, bias) = if x % 2 == 0 {
                (i.saturating_sub(1), bias_left)
            } else {
                ((i + 1).min(self.width - 1), bias_right)
            };
            // libjpeg's two edge pixels of a 4:2:2 row are the sample
            // itself; the general formula gives the same value there.
            *o = ((3 * column(i) + column(neighbour) + bias) >> shift) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expand(samples: &[u8], width: usize, h: usize, v: usize, y: usize, out: usize) -> Vec<u8> {
        let height = samples.len() / width;
        let plane = Plane {
            samples,
            stride: width,
            width,
            height,
            h,
            v,
        };
        let mut row = vec![0; out];
        plane.expand_row(y, &mut row);
        row
    }

    #[test]
    fn full_resolution_is_copied() {
        assert_eq!(expand(&[1, 2, 3], 3, 1, 1, 0, 3), [1, 2, 3]);
    }

    #[test]
    fn two_to_one_horizontally_is_a_triangle_filter() {
        let row = expand(&[0, 40, 200], 3, 2, 1, 0, 6);
        assert_eq!(row, [0, 10, 30, 80, 160, 200]);
    }

    #[test]
    fn two_to_one_vertically_leans_towards_the_nearer_row() {
        // One column, samples 0 then 100: the four pixels step between them.
        let column: Vec<u8> = (0..4)
            .map(|y| expand(&[0, 100], 1, 1, 2, y, 1)[0])
            .collect();
        assert_eq!(column, [0, 25, 75, 100]);
    }

    #[test]
    fn narrow_planes_are_repeated_as_libjpeg_does() {
        for v in [1, 2] {
            assert_eq!(expand(&[10, 90], 2, 2, v, 0, 4), [10, 10, 90, 90]);
        }
    }

    #[test]
    fn other_ratios_are_repeated_as_libjpeg_does() {
        assert_eq!(expand(&[1, 2], 2, 4, 1, 0, 8), [1, 1, 1, 1, 2, 2, 2, 2]);
        assert_eq!(expand(&[1, 2, 3], 3, 3, 1, 0, 7), [1, 1, 1, 2, 2, 2, 3]);
        assert_eq!(expand(&[7, 9], 1, 1, 4, 3, 1), [7]);
        assert_eq!(expand(&[7, 9], 1, 1, 4, 4, 1), [9]);
    }

    #[test]
    fn a_flat_plane_stays_flat_under_every_mode() {
        for value in [0, 1, 128, 254, 255] {
            let samples = [value; 12];
            for (h, v) in [(1, 1), (2, 1), (1, 2), (2, 2)] {
                for y in 0..3 * v {
                    let row = expand(&samples, 4, h, v, y, 4 * h - (h - 1));
                    assert!(row.iter().all(|&s| s == value), "{h}x{v} row {y}: {row:?}");
                }
            }
        }
    }
}
