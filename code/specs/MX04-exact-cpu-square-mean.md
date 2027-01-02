# MX04 Exact CPU square mean

This opt-in Matrix CPU stage evaluates an ordered binary32 square mean from
an immutable, dense little-endian input. It is the CPU route when a selected
accelerator cannot admit the residual values of the corresponding stage.
The entry point works independently of the device registry.

`matrix_cpu::ordered_square_mean_f32_le` takes 512 or 576 bytes and returns
one four-byte little-endian result by value. These extents correspond to 128
and 144 F32 words. The caller owns layout validation and must provide
the row-major residual order. The stage starts at positive zero. For each
word, it separately rounds the square and the addition to the running total
using round-to-nearest, ties-to-even. It divides the final total by the
exact word count and rounds once more. Underflow is gradual at every step.
Signed-zero inputs have positive-zero squares.

The stage rejects unsupported byte extents. It reports the first invalid
word or operation in traversal order. Non-finite input returns its index and
original word. A square or partial sum that rounds to infinity returns its
index and operation. No partial scalar escapes an error. The caller can
choose another route before publication. A backend fault and numerical
ineligibility are distinct decisions in the calling runtime.

The CPU entry point uses integer rounding on binary32 words, with no heap
allocation or dependency on the host floating-point environment. It leaves
the existing graph, wire format, planner, and ordinary reduction path intact.

Squares and aligned positive sums use an exact dyadic numerator. The
numerator's leading bit selects the output binade, and the discarded bits
determine rounding. The largest product or aligned sum fits in 48 bits.
Within the supported output range the rounding shift is between a left
shift of 23 bits and a right shift of 48 bits. The final division uses
the quotient and remainder of the scaled ratio.

Qualification checks gradual underflow in a square, partial sum and final
division. It also distinguishes reassociation and fused multiply-add, checks
non-finite and overflow diagnostics, and checks ties and exact byte handling.
Compare the integer result with an independently rounded IEEE binary32
reference across both lengths and generated exponent-boundary inputs.
