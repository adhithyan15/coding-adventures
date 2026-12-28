# Frozen native code observations

These observations bind the two benchmark binaries in build-manifest.json, built
from main40bd and sourcef156 with identical direct-rustc commands. They are not
a performance result or a portable instruction-count contract. Complete selected
function disassembly and symbol sizes are retained under each variant.

| Symbol | Control bytes | Candidate bytes |
| --- | ---: | ---: |
| scan | 3092 | false3088 + true3092 |
| scalar literal helper | 892 | false844 + true898 |
| workspace_bytes | 733 | 733 |

The candidate emits two scan bodies. Its two helper families together grow by
3938bytes relative to the control family; other symbol/layout changes mean the
entire linked .text grows by3644bytes (2363077→2366721). Whole binary data/BSS
also differ, so aggregate file size alone is not a runtime explanation.

The false literal body still calls workspace_bytes at0x1d28f0, compares its
checked result with the dynamic limit, and assigns modeled workspace before
start work/live checks. At0x1d2a5c–0x1d2a71 it retains decode and work admission
and corresponding Usage stores before the comparison at0x1d2a75. It omits the
execution-entry store and the per-scalar saturated receipt update. The true
body retains entry at0x1d2c42 and its scalar receipt increment/saturation/store
at0x1d2dd9–0x1d2de7, after the decode/work prefix and before comparison.

Addresses and register/field offsets describe only this artifact. The checked
and literal source diff plus functional controls establish which fields are
logical Usage versus diagnostics; Rust struct layout is not a public ABI.
No code generation observation establishes lower latency. Cloned scan bodies,
helper placement and changed reported-path register allocation are potential
confounders for attribution and must be checked against the fresh paired data.
