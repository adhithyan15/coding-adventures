#include <metal_stdlib>
using namespace metal;

inline uint packed_word(device const uchar *bytes, uint index) {
    const uint offset = index * 2u;
    return uint(bytes[offset]) | (uint(bytes[offset + 1u]) << 8u);
}

inline uint fp16_word(uint word) {
    const uint sign = (word & 0x8000u) << 16u;
    const uint exponent = (word >> 10u) & 31u;
    const uint fraction = word & 1023u;
    if (exponent == 31u) {
        return fraction == 0u ? (sign | 0x7f800000u) : 0x7fc00000u;
    }
    if (exponent != 0u) {
        return sign | ((exponent + 112u) << 23u) | (fraction << 13u);
    }
    if (fraction == 0u) {
        return sign;
    }
    // A binary16 subnormal is fraction * 2^-24. Its top bit is in 0...9.
    uint top = 0u;
    for (uint rest = fraction; rest > 1u; rest >>= 1u) {
        ++top;
    }
    return sign | ((top + 103u) << 23u) | ((fraction << (23u - top)) & 0x007fffffu);
}

inline uint bf16_word(uint word) {
    const bool nan = (word & 0x7f80u) == 0x7f80u && (word & 127u) != 0u;
    return nan ? 0x7fc00000u : word << 16u;
}

kernel void widen_owned_fp16(device const uchar *input [[buffer(0)]],
                            device uint *output [[buffer(1)]],
                            constant uint &count [[buffer(2)]],
                            uint index [[thread_position_in_grid]]) {
    if (index < count) {
        output[index] = fp16_word(packed_word(input, index));
    }
}

kernel void widen_owned_bf16(device const uchar *input [[buffer(0)]],
                            device uint *output [[buffer(1)]],
                            constant uint &count [[buffer(2)]],
                            uint index [[thread_position_in_grid]]) {
    if (index < count) {
        output[index] = bf16_word(packed_word(input, index));
    }
}
