@group(0) @binding(0) var<storage, read> lhs: array<u32>;
@group(0) @binding(1) var<storage, read> rhs: array<u32>;
@group(0) @binding(2) var<storage, read_write> result: array<u32>;

const SIGN: u32 = 0x80000000u;
const FRACTION: u32 = 0x007fffffu;
const HIDDEN: u32 = 0x00800000u;
const INFINITY: u32 = 0x7f800000u;
const QUIET_NAN: u32 = 0x7fc00000u;

// Return the 48-bit product in little-endian 32-bit words.
fn product_words(a: u32, b: u32) -> vec2<u32> {
    let a0 = a & 4095u;
    let a1 = a >> 12u;
    let b0 = b & 4095u;
    let b1 = b >> 12u;
    let low = a0 * b0;
    let middle = a0 * b1 + a1 * b0 + (low >> 12u);
    let high = a1 * b1 + (middle >> 12u);
    return vec2<u32>(
        (low & 4095u) | ((middle & 4095u) << 12u) | ((high & 255u) << 24u),
        high >> 8u,
    );
}

// Every caller requires a quotient no wider than 24 bits before rounding.
fn round_right(words: vec2<u32>, amount: u32) -> u32 {
    if (amount == 0u) {
        return words.x;
    }
    if (amount >= 49u) {
        return 0u;
    }

    var quotient: u32;
    if (amount < 32u) {
        quotient = (words.x >> amount) | (words.y << (32u - amount));
    } else {
        quotient = words.y >> (amount - 32u);
    }

    let guard_index = amount - 1u;
    var guard: bool;
    var sticky: bool;
    if (guard_index < 32u) {
        guard = ((words.x >> guard_index) & 1u) != 0u;
        sticky = (words.x & ((1u << guard_index) - 1u)) != 0u;
    } else {
        let upper_index = guard_index - 32u;
        guard = ((words.y >> upper_index) & 1u) != 0u;
        sticky = words.x != 0u || (words.y & ((1u << upper_index) - 1u)) != 0u;
    }
    return quotient + select(0u, 1u, guard && (sticky || ((quotient & 1u) != 0u)));
}

fn multiply_bits(a: u32, b: u32) -> u32 {
    let sign = (a ^ b) & SIGN;
    let left = a & ~SIGN;
    let right = b & ~SIGN;
    if (left > INFINITY || right > INFINITY) {
        return QUIET_NAN;
    }
    if (left == INFINITY || right == INFINITY) {
        return select(sign | INFINITY, QUIET_NAN, left == 0u || right == 0u);
    }
    if (left == 0u || right == 0u) {
        return sign;
    }

    let left_field = left >> 23u;
    let right_field = right >> 23u;
    let left_mantissa = (left & FRACTION) | select(HIDDEN, 0u, left_field == 0u);
    let right_mantissa = (right & FRACTION) | select(HIDDEN, 0u, right_field == 0u);
    let left_scale = select(i32(left_field) - 150, -149, left_field == 0u);
    let right_scale = select(i32(right_field) - 150, -149, right_field == 0u);
    let scale = left_scale + right_scale;
    let words = product_words(left_mantissa, right_mantissa);
    var top: i32;
    if (words.y == 0u) {
        top = i32(firstLeadingBit(words.x));
    } else {
        top = 32 + i32(firstLeadingBit(words.y));
    }
    var exponent = top + scale;

    if (exponent < -126) {
        let unit_scale = scale + 149;
        // In this branch a left-shifted product has at most 23 bits.
        if (unit_scale >= 0) {
            return sign | (words.x << u32(unit_scale));
        }
        return sign | round_right(words, u32(-unit_scale));
    }

    let shift = top - 23;
    var mantissa: u32;
    if (shift > 0) {
        mantissa = round_right(words, u32(shift));
    } else {
        mantissa = words.x << u32(-shift);
    }
    if (mantissa == 0x01000000u) {
        mantissa = mantissa >> 1u;
        exponent = exponent + 1;
    }
    if (exponent > 127) {
        return sign | INFINITY;
    }
    return sign | (u32(exponent + 127) << 23u) | (mantissa & FRACTION);
}

@compute @workgroup_size(64)
fn multiply_f32(@builtin(global_invocation_id) global: vec3<u32>) {
    let lane = global.x;
    if (lane < arrayLength(&result)) {
        result[lane] = multiply_bits(lhs[lane], rhs[lane]);
    }
}
