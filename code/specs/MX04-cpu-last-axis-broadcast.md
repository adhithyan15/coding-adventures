# MX04 — CPU last-axis broadcast

The CPU Broadcast evaluator can repeat raw tensor words directly when
the source and target have the same nonempty rank and identical prefix
dimensions, and the last source dimension grows from one. A source word
at prefix offset `i` fills the corresponding contiguous target row
`[i × width, (i + 1) × width)`. The target row width is the last target
dimension. Use one result allocation and copy the element's little-endian
bytes unchanged into each target slot. There are no per-row allocations
or coordinate divisions in this path.

The normal dispatch still checks dtype, shape and source extent, stages
the result, and performs its checked destination write. Input and
destination aliases therefore read the original source bytes. A short
destination fails before any destination bytes change, and a larger
destination retains its trailing bytes. The path applies to the CPU's
one-, four- and eight-byte words, preserving every bit including
floating-point NaN payloads and both zero signs. Empty targets, scalar
or whole-block replication, identity shapes and other expansion forms
keep their existing handling.

Verify the result through ordinary CPU dispatch using an independent
coordinate oracle over seeded shapes, raw words and the profiled decoder
extents. Include aliasing, an oversized destination and a short
destination. Time the release evaluator separately from the graph and
hold the raw data and typed extents fixed across both exact builds.
