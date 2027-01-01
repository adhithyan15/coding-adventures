# MX04 — Paired placement timing

## Contract

Measure the same admitted graph, inputs, output contract, and timing envelope
for two placement candidates in each caller-defined block. For example, a caller
can alternate the CPU and mixed execution order to reduce time-of-run bias.
The caller verifies comparable execution, controls warm-up and order, and
supplies one positive duration in nanoseconds per arm. The summarizer uses
caller measurements. Scheduling and memory admission are separate operations.

Given 5 through 1,024 complete blocks, form one exact signed value per block:
baseline duration minus alternative duration. Positive savings favor the
alternative. Sort the differences and return the nearest-rank 25th, 50th and
75th percentiles and sample count. The rank of percentile `k/4` is the
one-based index `ceil(k * count / 4)` for `k` equal to 1, 2 or 3. The 50th
percentile selects the lower middle observation for an even count. Every
reported point comes from a measured block. Use signed arithmetic wide enough
to preserve the entire positive-duration `u64` domain.

The call checks the block count before touching any sample, then rejects the
first zero duration with its input index before preparing the working vector.
Zero indicates unresolved timing. The caller must handle missing or invalid
arms as incomplete observations before submitting blocks. The summarizer consumes
read-only data, uses at most 1,024 signed differences, and returns the same
result for any reordering of complete blocks. It depends on no host services.

## Interpreting the result

The interquartile range describes dispersion in measured paired differences.
Use separate statistical analysis for confidence, drift or sample dependence.
A caller can require that the lower quartile exceed a stated margin before
considering a switch. A shared fixed cost after both lanes join belongs in
the matched timing envelope for both arms.

Taking two independent medians and subtracting can reverse the sign. In block
order, baseline durations of `[1, 2, 91, 100, 100]` and alternative durations of
`[90, 1, 90, 99, 200]` give a paired median of 1 ns and a difference of
unpaired medians of 1 ns. Permuting the alternative samples to
`[90, 200, 99, 90, 1]` keeps both unpaired medians fixed but changes the paired
median to -8 ns. Preserve the pairing when preparing observations.
