// Copy bits through integer storage so the device never consumes an
// unscaled subnormal in the small-operand path.
inline float lift(uint bits) {
    uint magnitude = bits & 0x7fffffffu;
    uint exponent = magnitude >> 23;
    if (exponent != 0) {
        return as_float(bits + (24u << 23));
    }
    uint lifted = as_uint(convert_float(magnitude) * 0x1.0p-125f);
    return as_float(lifted | (bits & 0x80000000u));
}

inline uint restore(float scaled) {
    uint bits = as_uint(scaled);
    uint exponent = (bits & 0x7fffffffu) >> 23;
    if (exponent == 0) {
        return bits;
    }
    if (exponent > 24u) {
        return bits - (24u << 23);
    }
    uint significand = (bits & 0x007fffffu) | 0x00800000u;
    return (bits & 0x80000000u) | (significand >> (25u - exponent));
}

inline uint add_bits(uint a, uint b) {
    uint largest_exp = max((a >> 23) & 255u, (b >> 23) & 255u);

    // At exponent 26 and above even the lower gap at a power of two
    // has a half-width at least as large as the smallest normal.
    // A subnormal input cannot change that result. Cancellation of
    // two normals in this range also cannot yield a subnormal.
    return largest_exp <= 25u
        ? restore(lift(a) + lift(b))
        : as_uint(as_float(a) + as_float(b));
}

__kernel void add_f32(__global const uint *left, __global const uint *right,
                      __global uint *result) {
    size_t index = get_global_id(0);
    result[index] = add_bits(left[index], right[index]);
}
