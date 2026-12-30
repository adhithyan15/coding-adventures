#pragma OPENCL FP_CONTRACT OFF

__kernel void affine_f32(__global const uint *input, __global const uint *scale,
                         __global const uint *bias, __global uint *output) {
    size_t index = get_global_id(0);
    uint product = multiply_bits(input[index], scale[index]);
    output[index] = add_bits(product, bias[index]);
}
