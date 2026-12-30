static ulong round_shift(ulong value, uint amount) {
    if (amount == 0u) {
        return value;
    }
    if (amount >= 64u) {
        // The exact product has at most 48 bits.
        return 0ul;
    }
    const ulong quotient = value >> amount;
    const ulong midpoint = 1ul << (amount - 1u);
    const ulong remainder = value & ((midpoint << 1u) - 1ul);
    return quotient + (remainder > midpoint || (remainder == midpoint && (quotient & 1ul)));
}

static uint multiply_bits(uint a, uint b) {
    const uint sign_mask = 0x80000000u;
    const uint fraction_mask = 0x007fffffu;
    const uint hidden_bit = 0x00800000u;
    const uint infinity = 0x7f800000u;
    const uint quiet_nan = 0x7fc00000u;
    const uint sign = (a ^ b) & sign_mask;
    const uint left = a & ~sign_mask;
    const uint right = b & ~sign_mask;

    if (left > infinity || right > infinity) {
        return quiet_nan;
    }
    if (left == infinity || right == infinity) {
        return left == 0u || right == 0u ? quiet_nan : sign | infinity;
    }
    if (left == 0u || right == 0u) {
        return sign;
    }

    const uint left_field = left >> 23u;
    const uint right_field = right >> 23u;
    const uint left_mantissa = (left & fraction_mask) | (left_field == 0u ? 0u : hidden_bit);
    const uint right_mantissa = (right & fraction_mask) | (right_field == 0u ? 0u : hidden_bit);
    const int left_scale = left_field == 0u ? -149 : (int)left_field - 150;
    const int right_scale = right_field == 0u ? -149 : (int)right_field - 150;
    const ulong exact = (ulong)left_mantissa * (ulong)right_mantissa;
    const int top = 63 - (int)clz(exact);
    const int scale = left_scale + right_scale;
    int exponent = top + scale;

    if (exponent < -126) {
        // Round directly in units of the smallest subnormal.
        const int unit_scale = scale + 149;
        const ulong units = unit_scale < 0
            ? round_shift(exact, (uint)-unit_scale)
            : exact << (uint)unit_scale;
        return sign | (uint)units;
    }

    const int shift = top - 23;
    ulong mantissa = shift > 0 ? round_shift(exact, (uint)shift) : exact << (uint)-shift;
    if (mantissa == 0x01000000ul) {
        mantissa >>= 1u;
        exponent++;
    }
    if (exponent > 127) {
        return sign | infinity;
    }
    return sign | ((uint)(exponent + 127) << 23u) | ((uint)mantissa & fraction_mask);
}

__kernel void multiply_f32(
    __global const uint *a, __global const uint *b, __global uint *output
) {
    const size_t index = get_global_id(0);
    output[index] = multiply_bits(a[index], b[index]);
}
