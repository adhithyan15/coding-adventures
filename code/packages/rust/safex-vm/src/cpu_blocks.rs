//! CPU backend choices, separate from semantic IR and checked plan facts.
//! SIMD emission must be inspected in the actual artifact. No host service,
//! target probe or foreign code is acquired by this portable implementation.

/// Options for portable CPU bulk execution, without changing pattern semantics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuBulkOptions {
    /// Permit bounded block comparisons. Default false retains scalar execution.
    /// True does not guarantee block entry or compiler-generated SIMD.
    pub allow_blocks: bool,
}

pub(crate) const KERNEL_ID: &str = "portable-mismatch-mask16-v1";

/// Bit i says lane i differs. Fixed array bounds prevent over-reading and the
/// return type cannot name a lane beyond this block. Keep the actual kernel
/// visible as a separate function for artifact inspection.
#[inline(never)]
pub(crate) fn mismatch_mask16(left: &[u8; 16], right: &[u8; 16]) -> u16 {
    let mut mask = 0_u16;
    for lane in 0..16 {
        mask |= u16::from(left[lane] != right[lane]) << lane;
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_mask_and_every_byte_pair_have_the_expected_bits() {
        let left = [b'a'; 16];
        for expected in 0..=u16::MAX {
            let right =
                std::array::from_fn(|lane| left[lane] ^ u8::from(expected & (1 << lane) != 0));
            assert_eq!(mismatch_mask16(&left, &right), expected);
        }
        for a in 0..=u8::MAX {
            for b in 0..=u8::MAX {
                let mut right = [a; 16];
                right[0] = b;
                assert_eq!(mismatch_mask16(&[a; 16], &right), u16::from(a != b));
            }
        }
    }
}
