## Round tiny fused products with a zero addend

The Rust direct and pipelined FMA share the multiplier's gradual packer
for finite nonzero tiny products with a signed zero addend. It rounds
the full product once for FP32, FP16, and BF16.
