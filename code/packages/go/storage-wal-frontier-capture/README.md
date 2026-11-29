# WAL frontier capture

`Validate` and `Capture` preserve the original three-copy reservation contract. They validate the WAL/data and checkpoint intervals before admitting the minimally sized frontier pages, read three copies in physical order, treat nonzero page padding as a nonvote, and return the exact three-copy quorum selection.

`ValidateBank` and `CaptureBank` add a four-page, two-bank reservation using the same geometry, block-width, overlap and ordered-read rules. `CaptureBank` reads slots 0 through 3 in order and applies the four-copy bank selector. Nonzero padding makes that slot ineligible while retaining its position. Both capture methods are read-only and preserve the first lower read or width error.

The caller supplies a stable view of durable device bytes for the duration of a capture. Reads may advance an underlying timed device; neither capture method writes or flushes.
