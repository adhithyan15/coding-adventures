@group(0) @binding(0) var<storage, read> lhs: array<u32>;
@group(0) @binding(1) var<storage, read> rhs: array<u32>;
@group(0) @binding(2) var<storage, read_write> result: array<u32>;

const SIGN: u32 = 0x80000000u;
const FRACTION: u32 = 0x007fffffu;
const HIDDEN: u32 = 0x00800000u;
const INFINITY: u32 = 0x7f800000u;
const QUIET_NAN: u32 = 0x7fc00000u;

// Round-to-odd alignment records any nonzero discarded fragment.
// The extended significand is at most 27 bits.
fn shift_right_jam(value: u32, distance: u32) -> u32 {
    if (distance == 0u) {
        return value;
    }
    if (distance >= 32u) {
        return select(0u, 1u, value != 0u);
    }
    let remainder_mask = (1u << distance) - 1u;
    return (value >> distance) | select(0u, 1u, (value & remainder_mask) != 0u);
}

// Only the 3-bit normal path and 4-bit carry path call this helper.
fn round_nearest_even(value: u32, distance: u32) -> u32 {
    let quotient = value >> distance;
    let remainder = value & ((1u << distance) - 1u);
    let half = 1u << (distance - 1u);
    return quotient + select(0u, 1u, remainder > half || (remainder == half && (quotient & 1u) != 0u));
}

fn add_bits(a: u32, b: u32) -> u32 {
    let swap = (a & ~SIGN) < (b & ~SIGN);
    let larger = select(a, b, swap);
    let smaller = select(b, a, swap);
    let large_magnitude = larger & ~SIGN;
    let small_magnitude = smaller & ~SIGN;
    let sign = larger & SIGN;
    let subtract = ((larger ^ smaller) & SIGN) != 0u;

    if (large_magnitude > INFINITY) {
        return QUIET_NAN;
    }
    if (large_magnitude == INFINITY) {
        return select(larger, QUIET_NAN, small_magnitude == INFINITY && subtract);
    }
    if (small_magnitude == 0u) {
        return select(larger, a & b & SIGN, large_magnitude == 0u);
    }

    let large_field = large_magnitude >> 23u;
    let small_field = small_magnitude >> 23u;
    var exponent = max(1u, large_field);
    let distance = exponent - max(1u, small_field);
    let large = ((large_magnitude & FRACTION) | select(0u, HIDDEN, large_field != 0u)) << 3u;
    let small = ((small_magnitude & FRACTION) | select(0u, HIDDEN, small_field != 0u)) << 3u;
    let aligned = shift_right_jam(small, distance);

    var extended: u32;
    if (subtract) {
        extended = large - aligned;
    } else {
        extended = large + aligned;
    }
    if (extended == 0u) {
        return 0u;
    }

    var rounded: u32;
    if (extended >= (HIDDEN << 4u)) {
        // Rounding the unshifted carry keeps the original sticky information.
        rounded = round_nearest_even(extended, 4u);
        exponent = exponent + 1u;
    } else {
        // Stop at the subnormal exponent even if the hidden bit is absent.
        let left_shift = min(26u - firstLeadingBit(extended), exponent - 1u);
        rounded = round_nearest_even(extended << left_shift, 3u);
        exponent = exponent - left_shift;
    }

    if (rounded >= (HIDDEN << 1u)) {
        rounded = rounded >> 1u;
        exponent = exponent + 1u;
    }
    if (exponent >= 255u) {
        return sign | INFINITY;
    }

    let field = select(exponent, 0u, exponent == 1u && rounded < HIDDEN);
    return sign | (field << 23u) | (rounded & FRACTION);
}

@compute @workgroup_size(64)
fn add_f32(@builtin(global_invocation_id) global: vec3<u32>) {
    let lane = global.x;
    if (lane < arrayLength(&result)) {
        result[lane] = add_bits(lhs[lane], rhs[lane]);
    }
}
