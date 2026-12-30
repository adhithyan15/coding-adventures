# MatrixIR Slice on Metal

The native Metal executor supports one-axis MatrixIR `Slice` on row-major
non-scalar F32 tensors. It advertises the existing wire tag `0x1C`
so the planner can keep convolution windows on the GPU. Collapsed indexing
supports higher ranks for Slice. The general Metal rank profile remains four.

The slice uses an axis, inclusive start, exclusive end, and positive step.
The bounds satisfy `start <= end <= input[axis]`. The output keeps the other
dimensions and has `ceil((end - start) / step)` entries on that axis. The Metal
limit is 16 MiB per tensor. Empty outputs access no buffers and issue no GPU
command.

A nonempty slice checks descriptor consistency and the physical capacities of
distinct input and output buffers before encoding a GPU command. Missing,
aliased or undersized buffers cause a runtime error before the Slice writes
any data. Other operations already executed in the dispatch retain their
effects.

Let `I` and `O` denote the input and output extents along the selected axis.
Let `J` denote the product of the dimensions after that axis, or one if there
are none. For an output linear index `g`, set `j = g % J`,
`s = (g / J) % O`, and `p = (g / J) / O`. The input index is
`(p * I + start + s * step) * J + j`. The kernel copies the 32-bit word
verbatim, including signed zeros, subnormals and NaN payloads.

Qualification compares bytes against an independent coordinate walk across
ranks and axes. It exercises stepped and empty intervals, the largest step,
descriptor and device-buffer failures, and successful retry. A bounded SAT
check covers the mapping and replays a deliberately incorrect stride.
