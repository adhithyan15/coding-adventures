# Matching instructions and allocation churn

Three bounded 8 KiB H1 cases pass complete capture-output checks before and
after one SafeX call. Callgrind collects only `profiled_search` and its callees;
DHAT allocation points are filtered by the same frame in their call chains.
Preparation and oracle calls are excluded. Returned-result destruction is
outside the collection boundary. Every in-scope allocation point is retained
in [scoped-allocations.json](scoped-allocations.json), with raw Callgrind traces
and exclusive instruction annotations alongside it. No raw corpus patterns
are included.

| Index | Groups | Returned matches | Allocated blocks | Allocated bytes | Scoped instructions |
|---|---:|---:|---:|---:|---:|
| 5580 | 2 | 0 | 18,803 | 679,544 | 20,741,680 |
| 21464 | 1 | 0 | 28,398 | 795,880 | 12,370,858 |
| 50273 | 0 | 186 | 15 | 33,000 | 15,442,117 |

The failing capture cases allocate repeatedly despite returning no matches.
Index 5580 has 6,248 blocks on initial capture-slot stacks and 12,548 on
Rc copy-on-write stacks; index 21464 has 15,846 and 12,548 respectively. These
account for all but seven/four allocated blocks. This identifies capture-state
churn, rather than returned-result storage, as a concrete cost. Total allocated
bytes are not peak live memory and do not replace SafeX's resource accounting.

The zero-group control has little allocation churn. Its look-window interpreter
accounts for 7,612,254 exclusive instructions, 49.30% of the scoped total.
The same function accounts for 7,239,501 instructions (34.90%) on index 5580.
This is a separate dispatch/interpreter lead; removing capture allocations
cannot resolve it. Inclusive costs overlap and must not be summed.

These initial function-level traces use the pinned generic-CPU/frame-pointer
artifact in the JSON. Cargo stripped DWARF despite the requested RUSTFLAGS
debuginfo, so source locations are unknown while named symbols remain. The
corrected separate profiler build explicitly enables Cargo release debug and
disables stripping, with emitted debug sections verified. It does not
retroactively change these traces. Instruction counts are instrumented generic
code, not native cycle timings or a fixed-target verdict. No runtime change
is released by this evidence. Existing held capture/look variants remain held.

Neither PCRE2 nor RE2 is linked or invoked here. The corpus is the verified
user-provided historical PyPI input. The harness's separate dependency and
capability-manifest blockers remain explicit; these profiles are not a
capability certificate or full H1 publication.
