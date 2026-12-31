## Keep sticky-only alignment for large addition exponent gaps

The direct and pipelined adders reduce a fully shifted significand to its
sticky bit. FP32 and BF16 alignment now handles gaps of 64 or more without
a host shift overflow or wrapped release result. The FP16 alignment and
existing rounding stages keep their format rules.
