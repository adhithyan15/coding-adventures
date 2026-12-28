# SAFEX33 — Measure singleton literal views without conflating costs

## Question

SAFEX21's prepaid singleton-Seq view can expose an existing literal trie while
preserving the original source-bearing IR. Fewer VM instructions establish no
native speedup. This experiment separately asks what the view costs to compile,
what it saves during matching, and whether already-flat or ineligible patterns
regress. It sets no speed target and changes no execution default.

## Frozen inputs and independent expectations

Prepare a finite, closed fixture before compiling or timing the new harness.
Use eight named families: ASCII alternatives; shared prefixes; equal-byte-width
UTF-8 alternatives with different scalar counts; NUL; duplicate words;
leftmost-first prefix alternatives followed by a continuation; a mixed literal
and ASCII-class choice; and sixteen small keywords. Each has direct arms, one
singleton wrapper per arm, and three wrappers per arm, with the same outer
grouping. Include AtStart, WholeText and Search scopes, representative hits,
misses, empty text and longer UTF-8 inputs. Keep cases small enough to audit.

The prefix and mixed-class controls exercise VM semantics; they are not claims
that the current restricted frontend profiles admit those sources. Expectations
come from an independently implemented finite regular-language endpoint model
over literal, sequence, choice and ASCII class descriptions. It retains branch
order and continuation retry; scope constraints apply before selecting a match.
No capture, PEG, repetition, corpus-frequency or broad dialect claim belongs to
this fixture. Synthetic cases establish conformance and mechanism diagnostics,
not workload representativeness.

Freeze model, fixture and harness hashes before native comparison. Bind a
separately qualified candidate checkpoint and a mainline control whose relevant
source/dependency closure is independently checked. Extract immutable snapshots
into a new directory, never overwrite historical native/profile artifacts, and
pin the compiler, flags, linked reference dependencies and source identities.

## Functional and execution preflight

Both variants must agree with every authored selected span and Boolean result.
For a given variant/program, ordinary and reported APIs must agree on results;
Usage-bearing APIs must agree with that same program's requested receipt.
Programs that differ may legitimately have different Usage. Do not erase any
budget check or compare those different programs as if they owed equal steps.

Record original IR shapes and actual validated instruction listings, program
sizes, execution selection and receipts. Eligible grouped choices should expose
the same executable program as their direct counterpart; prefix/mixed controls
must retain their policy gates. Keep diagnostic operations outside timed loops.
Frozen-source independent review and full affected qualification precede timing.
Public instruction inspection exposes only PC, opcode and logical charges;
record its instruction count without representing it as complete operand,
target, table or program-byte identity. Stronger full-program comparisons come
from the separately reviewed private core tests, not this public listing.

## Separate measurement cohorts

Compile measurements borrow already constructed IR and include the checked
constructor and destruction of its result. They exclude fixture parsing and IR
construction, whose cost is not being compared here. Matching measurements use
already compiled patterns. Measure ordinary `find` and `is_match` separately
from Usage-bearing and reported forms, with setup, model checks and output
outside timed loops. Keep a pinned Rust-regex comparison for the ordinary
operations only, with escaped/language-equivalent patterns and identical scope;
its absence of SafeX receipt semantics must be explicit.

Use identical release flags, including overflow checks, and CPU affinity. Acquire
a coordinated quiet window before any timings; no concurrent build, coverage,
reference or profiling job may run. Use paired BAAB process order, alternating
within-process backend order, bounded adaptive batches and repeated samples.
Retain every raw row, iteration count, process wall/CPU window, command, stdout,
stderr and process inventory. Distinguish process-stage CPU/wall diagnostics
from API timings; neither corrects per-cell scheduler or frequency noise.

Summaries must include regressions, flat/ineligible controls and paired-control
drift as well as improvements. Compile cost and matching cost remain separate;
any amortization illustration must use its stated number of matching calls and
must not present a universal break-even point. Validate raw-row completeness and
recompute summaries independently. Static program changes, synthetic workloads,
single-host measurements and partial tool/loader inventories remain explicit
limits. Mixed results stay mixed; release acceptance requires its own review.
