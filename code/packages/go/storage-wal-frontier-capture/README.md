# WAL frontier capture

`Validate` composes the existing WAL/data and checkpoint admission rules, then
admits exactly three minimal-width frontier pages outside those regions.
`Capture` validates the requested epoch before layout/device checks, reads the
three physical pages in ordinal order, treats nonzero page padding as a
nonvote, and returns the lower quorum selection with its original vote mask.

Physical read and width errors stop at the first failing block and preserve the
lower error. Capture performs no writes or flushes. Reads may advance an
underlying timed device; callers hold the stable device view for the duration
of the operation.
