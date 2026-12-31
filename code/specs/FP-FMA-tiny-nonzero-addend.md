# One rounding for tiny fused multiply-add results

The Rust educational floating-point simulator rounds a homogeneous FP32,
FP16, or BF16 `a * b + c` on the least-subnormal grid when the exact
magnitude is strictly below the smallest normal number. This applies to
finite canonical operands with nonzero multiplicands and addend. It
includes exact cancellation and an exactly tiny result that rounds into
the smallest normal. The bounds assume well-formed decoded canonical
words. Existing special values, zero-addend behavior, other layouts,
and the normal-result path keep their current semantics.

## Two alignment windows

Express the unrounded product and the addend as signed significands times
powers of two, in least-subnormal units. The addend is an integral number
of those units. Only the full product can have a fractional tail.

If both highest bits are at or below the smallest-normal binade, the
whole parts fit in signed integer arithmetic. Retain whether the product
tail is zero, below half, at half, or above half and its direction.
Add the whole signed parts first. A whole magnitude equal to the
smallest normal is tiny only when a nonzero tail points toward zero.

If the higher bit is above that binade, the larger term is at least twice
the smallest normal. Opposite signs and a leading-bit gap of at most one
are necessary for a tiny remainder. This near-cancellation case aligns
exactly to the finer term's least-significant bit. The largest supported
product has 48 bits. The exact shifted significands require at most 49
bits under the near-leading-bit bound. Only a tiny exact difference is
packed on the subnormal grid.

Round once using nearest-even. Compare the signed fractional tail to half
of a subnormal unit and use the parity of the summed whole part. Nonzero
negative exact values retain their sign even if rounding yields zero.
Exact cancellation produces positive zero. A rounded magnitude of one
smallest-normal unit uses the smallest normal encoding.

## Direct and staged execution

The direct and staged FMA use the same tiny-result helper, with access to the
unrounded product before the legacy alignment may discard low bits. A staged
tiny result travels through the existing bypass after alignment and occupies
its normal six ticks. A mixed stream returns one result per tick in submission
order. Other pipeline operations and GenericISA instruction encoding are
unchanged.

Verify above-half and even/odd tie cases, cancellation with a normal
addend and product, signed zero, carry to the smallest normal, wrong-layout
and normal-result controls, and a mixed stream. Compare exact dyadic
references across all three formats and native scalar FMA where available.
