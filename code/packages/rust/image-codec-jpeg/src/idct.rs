//! # idct.rs — the 8x8 inverse DCT, without allocating
//!
//! A block's 64 coefficients say how much of each of 64 cosine patterns the
//! block contains. Turning them back into samples is a sum:
//!
//! ```text
//!   f(x, y) = sum over u, v of  c(u) c(v) F(u, v) cos((2x+1)u pi/16) cos((2y+1)v pi/16)
//!   c(0) = sqrt(1/8),  c(other) = 1/2
//! ```
//!
//! The two cosines can be summed one after the other (rows, then columns),
//! which is 1024 multiplications a block instead of 4096. This is the
//! orthonormal DCT-III, the same transform as `dsp-dct`'s, on fixed arrays:
//! a decoder runs it for every block of the picture, so it must not allocate.

/// `basis[x][u] = c(u) cos((2x+1)u pi/16) * sqrt(8)`, so that the two passes
/// together need one final division by 8.
///
/// The scaling is what makes ties exact. In the columns u = 0 and u = 4 the
/// entries are exactly +1 or -1, so a block with only those frequencies is
/// whole numbers divided by 8: a sample that falls on exactly .5 stays there
/// and rounds up. With `c(0) = sqrt(1/8)` stored directly, its square lands
/// just under 1/8 and such samples round down.
pub(crate) struct Idct {
    basis: [[f32; 8]; 8],
}

impl Idct {
    pub(crate) fn new() -> Self {
        let mut basis = [[0.0f32; 8]; 8];
        // Sample positions are the odd numbers 1, 3, ..., 15.
        let positions = [1.0f32, 3.0, 5.0, 7.0, 9.0, 11.0, 13.0, 15.0];
        let frequencies = [0.0f32, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
        for (row, position) in basis.iter_mut().zip(positions) {
            for (value, u) in row.iter_mut().zip(frequencies) {
                let cos = (position * u * std::f32::consts::PI / 16.0).cos();
                *value = if u < 0.5 {
                    1.0
                } else if (u - 4.0).abs() < 0.5 {
                    cos.signum()
                } else {
                    std::f32::consts::SQRT_2 * cos
                };
            }
        }
        Self { basis }
    }

    /// The samples, row by row, of coefficients given row by row.
    pub(crate) fn transform(&self, coefficients: &[[f32; 8]; 8]) -> [[f32; 8]; 8] {
        let dot = |a: &[f32; 8], b: &[f32; 8]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        // Along each row of frequencies...
        let mut half = [[0.0f32; 8]; 8];
        for (out, row) in half.iter_mut().zip(coefficients) {
            for (value, basis) in out.iter_mut().zip(&self.basis) {
                *value = dot(row, basis);
            }
        }
        // ...then down each column of the result.
        let mut samples = [[0.0f32; 8]; 8];
        for (out, basis) in samples.iter_mut().zip(&self.basis) {
            for (row, &weight) in half.iter().zip(basis) {
                for (value, &partial) in out.iter_mut().zip(row) {
                    *value += weight * partial;
                }
            }
        }
        for sample in samples.as_flattened_mut() {
            *sample *= 0.125;
        }
        samples
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use dsp_dct::{idct_2d, DctNorm, DctType};

    /// The same answer as the general transform, on every single-coefficient
    /// block and on a dense one.
    #[test]
    fn matches_the_general_inverse_dct() {
        let idct = Idct::new();
        let mut blocks: Vec<Vec<f32>> = (0..64)
            .map(|at| (0..64).map(|i| if i == at { 100.0 } else { 0.0 }).collect())
            .collect();
        blocks.push((0..64u8).map(|i| f32::from(i) * 7.0 - 200.0).collect());
        for flat in blocks {
            let mut input = [[0.0f32; 8]; 8];
            for (value, &from) in input.iter_mut().flatten().zip(&flat) {
                *value = from;
            }
            let expected = idct_2d(&flat, 8, 8, DctType::III, DctNorm::Ortho).unwrap();
            for (a, b) in idct.transform(&input).iter().flatten().zip(expected) {
                assert!((a - b).abs() < 0.01, "{a} {b}");
            }
        }
    }
}
