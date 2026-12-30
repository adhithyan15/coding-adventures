# Scalar Elman checkpoint format, version 1

This record holds a scalar Elman cell's activation, fixed sequence length,
three shared parameters and the caller's committed update count. The record
can be used for prediction or to resume one-example SGD. The caller supplies
the next input, initial state, target and learning rate, and uses the stored
count to select its next example and schedule. It owns that schedule and any
publication or file handle.

## Wire layout

A complete record is 48 bytes. Integers and IEEE 754 binary64 words are
little-endian. The three finite parameter words round-trip without rounding,
including signed zero and subnormals.

| Offset | Size | Field |
|---|---:|---|
| 0 | 8 | Magic bytes `4e 56 45 4c 4d 41 4e 00` |
| 8 | 1 | Version `1` |
| 9 | 1 | Activation: linear `0`, sigmoid `1`, tanh `2`, ReLU `3` |
| 10 | 2 | Reserved bytes, both zero |
| 12 | 4 | Unsigned sequence length from 1 through 1,024 |
| 16 | 8 | Unsigned committed update count from 0 through 2⁵³−1 |
| 24 | 8 | Input weight |
| 32 | 8 | Recurrent weight |
| 40 | 8 | Bias |

The decoder validates length first, then header, sequence length, update
count and parameter finiteness. The encoder applies the same value checks
to its owned record. A valid input re-encodes to its original bytes.

A byte-reader entry point accepts a caller-provided `Read`. It checks for EOF
and reads at most 49 bytes, including the extra byte used to detect trailing
data. Short reads are normal. A read error, including interruption, is
reported as its closed error kind. An impossible byte count is rejected.
The caller can reopen or rewind after a source error. Validation yields an
owned replacement only on success, so callers can keep their previously
committed state on failure.

## Qualification

Exercise exact reference bytes, both signed zeros, subnormals, finite bounds,
unknown header values, every truncated size and trailing data. A seeded
finite-pattern property requires exact byte preservation. Inject short
reads, interruption, transfer errors and impossible counts, then verify a
successful retry. Check a bounded SAT model of field admission and replay
weakened-field witnesses through the exact decoder. Qualify an actual
fresh-process training continuation from a frozen record.
