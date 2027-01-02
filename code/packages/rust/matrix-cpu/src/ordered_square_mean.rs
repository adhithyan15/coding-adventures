//! Ordered, separately rounded binary32 square mean with gradual underflow.

use std::fmt;

const HIDDEN_BIT: u32 = 1 << 23;
const FRACTION_MASK: u32 = HIDDEN_BIT - 1;
const INFINITY: u32 = 0x7f80_0000;
const ABS_MASK: u32 = 0x7fff_ffff;
const MIN_QUANTUM_EXPONENT: i32 = -149;

/// Intermediate operation that overflowed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SquareMeanOperation {
    /// Multiplication of the input word by itself.
    Square,
    /// Addition of the rounded square to the running total.
    Sum,
}

/// No scalar is produced when an ordered square mean is refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrderedSquareMeanError {
    /// The byte length is neither 512 nor 576.
    UnsupportedExtent { bytes: usize },
    /// A non-finite input word at the indicated zero-based index.
    NonFinite { index: usize, word: u32 },
    /// A rounded square or accumulated sum became positive infinity.
    Overflow {
        index: usize,
        operation: SquareMeanOperation,
    },
}

impl fmt::Display for OrderedSquareMeanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedExtent { bytes } => {
                write!(
                    formatter,
                    "ordered square mean needs 512 or 576 bytes, got {bytes}"
                )
            }
            Self::NonFinite { index, word } => {
                write!(
                    formatter,
                    "non-finite F32 word {word:#010x} at index {index}"
                )
            }
            Self::Overflow { index, operation } => {
                write!(
                    formatter,
                    "ordered square mean {operation:?} overflow at index {index}"
                )
            }
        }
    }
}

impl std::error::Error for OrderedSquareMeanError {}

/// Evaluate one ordered square mean over 128 or 144 little-endian F32 words.
///
/// The caller supplies residuals in their intended traversal order. Every
/// square, addition from positive zero, and final division rounds separately
/// to nearest-even. The integer implementation preserves subnormals without
/// relying on the host's floating-point mode. Returns a little-endian F32
/// word. Input and output storage require no internal heap allocation.
pub fn ordered_square_mean_f32_le(residual: &[u8]) -> Result<[u8; 4], OrderedSquareMeanError> {
    let count = match residual.len() {
        512 => 128,
        576 => 144,
        bytes => return Err(OrderedSquareMeanError::UnsupportedExtent { bytes }),
    };

    let (words, _) = residual.as_chunks::<4>();
    let mut total = 0;
    for (index, &bytes) in words.iter().enumerate() {
        let word = u32::from_le_bytes(bytes);
        let magnitude = word & ABS_MASK;
        if magnitude >= INFINITY {
            return Err(OrderedSquareMeanError::NonFinite { index, word });
        }
        let (significand, power) = decode(magnitude);
        let square = round_dyadic(significand * significand, power * 2);
        if square == INFINITY {
            return Err(OrderedSquareMeanError::Overflow {
                index,
                operation: SquareMeanOperation::Square,
            });
        }
        total = add_positive(total, square);
        if total == INFINITY {
            return Err(OrderedSquareMeanError::Overflow {
                index,
                operation: SquareMeanOperation::Sum,
            });
        }
    }

    let (significand, power) = decode(total);
    Ok(round_positive(significand, power, count).to_le_bytes())
}

// A finite nonnegative word is significand × 2^power. Subnormals use
// the same quantum as the smallest normal binade, without its leading bit.
fn decode(word: u32) -> (u64, i32) {
    let exponent = (word >> 23) as i32;
    let fraction = word & FRACTION_MASK;
    let significand = if exponent == 0 {
        fraction
    } else {
        fraction | HIDDEN_BIT
    };
    (u64::from(significand), exponent.max(1) - 150)
}

fn add_positive(left: u32, right: u32) -> u32 {
    let smaller = left.min(right);
    let larger = left.max(right);
    if smaller == 0 {
        return larger;
    }
    let (small, small_power) = decode(smaller);
    let (large, large_power) = decode(larger);
    let gap = large_power - small_power;
    // At this gap even the largest 24-bit significand on the smaller
    // quantum contributes strictly less than half an ULP of the larger word.
    if gap >= 25 {
        return larger;
    }
    round_dyadic((large << gap) + small, small_power)
}

// A square or aligned positive sum has an exact dyadic value. Its
// output binade follows directly from the numerator's leading bit.
fn round_dyadic(numerator: u64, power: i32) -> u32 {
    if numerator == 0 {
        return 0;
    }
    let exponent = power + numerator.ilog2() as i32;
    if exponent > 127 {
        return INFINITY;
    }
    if exponent < MIN_QUANTUM_EXPONENT - 1 {
        return 0;
    }
    let quantum = (exponent - 23).max(MIN_QUANTUM_EXPONENT);
    let shift = quantum - power;
    let rounded = if shift <= 0 {
        numerator << -shift
    } else {
        // When the exponent is at least -150, the right shift is no
        // greater than the bit length of the (at most 48-bit) numerator.
        let discarded = numerator & ((1u64 << shift) - 1);
        let half = 1u64 << (shift - 1);
        let quotient = numerator >> shift;
        quotient + u64::from(discarded > half || (discarded == half && quotient & 1 != 0))
    };
    pack_rounded(rounded as u32, quantum)
}

// Round numerator × 2^power / divisor. The numerator has at most 48 bits
// and the divisor is at most 144. Select the output binade before rounding,
// then clamp the quantum to the subnormal floor.
fn round_positive(numerator: u64, power: i32, divisor: u64) -> u32 {
    if numerator == 0 {
        return 0;
    }
    let log_difference = numerator.ilog2() as i32 - divisor.ilog2() as i32;
    let reaches_power = if log_difference < 0 {
        (numerator << -log_difference) >= divisor
    } else {
        numerator >= (divisor << log_difference)
    };
    let exponent = power + log_difference - i32::from(!reaches_power);
    if exponent > 127 {
        return INFINITY;
    }
    if exponent < MIN_QUANTUM_EXPONENT - 1 {
        return 0;
    }

    let quantum = (exponent - 23).max(MIN_QUANTUM_EXPONENT);
    let shift = power - quantum;
    // The scaled quotient is in [1/2, 2^24). Upscaling the numerator
    // gives less than divisor × 2^24; upscaling the divisor gives at most
    // twice the numerator. Both shifts and twice the remainder fit in u64.
    let (scaled_numerator, scaled_divisor) = if shift < 0 {
        (numerator, divisor << -shift)
    } else {
        (numerator << shift, divisor)
    };
    let quotient = scaled_numerator / scaled_divisor;
    let twice_remainder = (scaled_numerator % scaled_divisor) * 2;
    let round_up = twice_remainder > scaled_divisor
        || (twice_remainder == scaled_divisor && quotient & 1 != 0);
    let rounded = (quotient + u64::from(round_up)) as u32;
    pack_rounded(rounded, quantum)
}

fn pack_rounded(rounded: u32, quantum: i32) -> u32 {
    if rounded < HIDDEN_BIT {
        return rounded;
    }
    // Adding the explicit leading bit restores the exponent field. If
    // rounding carried into a new binade, the same addition advances it.
    // The carry at exponent 127 encodes positive infinity.
    (((quantum + 149) as u32) << 23) + rounded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_addition_gaps_preserve_nearest_even() {
        let one = 0x3f80_0000;
        let odd = one + 1;
        let half_ulp = 0x3380_0000;
        let below_half_ulp = half_ulp - 1;
        assert_eq!(add_positive(one, half_ulp), one);
        assert_eq!(add_positive(odd, half_ulp), one + 2);
        assert_eq!(add_positive(odd, below_half_ulp), odd);
        assert_eq!(add_positive(below_half_ulp, odd), odd);
    }

    #[test]
    fn packing_ties_and_carries() {
        assert_eq!(round_dyadic(1, -150), 0);
        assert_eq!(round_dyadic(3, -150), 2);
        assert_eq!(round_dyadic(0x00ff_ffff, -150), 0x0080_0000);
        assert_eq!(round_dyadic(0x01ff_ffff, 103), 0x7f80_0000);
    }

    #[test]
    fn every_possible_bit_size_and_exponent_matches_ratio_rounding() {
        let mut state = 0xf902_51da_1128_2480u64;
        for bits in 1..=48 {
            for power in -298..=208 {
                for delta in [0, 1, 3, 7] {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let mask = (1u64 << (bits - 1)) - 1;
                    let significand = (1u64 << (bits - 1)) | ((state ^ delta) & mask);
                    for value in [significand, (1u64 << bits) - 1] {
                        assert_eq!(
                            round_dyadic(value, power),
                            round_positive(value, power, 1),
                            "n={value:x}, p={power}"
                        );
                    }
                }
            }
        }
    }
}
