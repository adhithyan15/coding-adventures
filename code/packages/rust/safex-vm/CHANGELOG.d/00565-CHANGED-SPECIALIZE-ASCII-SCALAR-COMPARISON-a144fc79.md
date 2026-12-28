### Changed - specialize ASCII scalar comparison

Removed full Unicode decoding from the checked ASCII literal scalar routine.
EOF precedes logical charging; decode/work admission precedes a single bounded
byte load. Equal bytes preserve UTF-8 boundaries and every non-ASCII lead byte
is an immediate mismatch. Logical usage, first typed failures, span/result
conversion, profile eligibility and default options are preserved.

Added 91,648 finite comparisons covering all ASCII bytes and every valid UTF-8
leading-byte region under four budget settings, plus an owned high-bit-folding
control that produces a false match and changes a typed-error prefix. Existing
finite/seeded, scalar/block/reference checks remain required. Native measurements
and full qualification precede release; no new SIMD or broad speed claim follows.

Completed trace/nontrace BUILD (176/175 library tests), bounded fuzzing and fresh
native conformance. Retained the source-bound B-A-A-B local diagnostic and all
5,488 compressed samples, with ranges and unchanged-path controls. Findings
remain scoped to the checked literal profile and the measured host.
