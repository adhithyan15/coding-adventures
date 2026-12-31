## Round tiny multiplier products directly in subnormal units

The direct and pipelined multipliers round the exact product once when it
falls below the smallest normal. Correct FP32, FP16, and BF16 rounding
preserves signed underflow to zero, resolves halfway ties, and permits a
carry into the smallest normal.
