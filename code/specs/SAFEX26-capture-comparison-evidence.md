# Full-capture and cache-lifetime profiling evidence

Retain the four forward/reverse/reverse/forward runs of the SAFEX24 four-way
capture diagnostic on the production VM and fixed historical PyPI input.
The artifact contains every selected row, complete source/binary/corpus
identity, run order and CPU-quota counters. No raw corpus patterns are included.

All 49 selected cases must pass complete span/group equality before timing,
for both reused and fresh PikeVM caches. Compare SafeX's full regex output
with PikeVM's full output, and retain the separate span-only control. Report
an arithmetic mean of per-run medians per case, followed by per-case ratios;
any cross-case median is unweighted and explicitly labelled. No stopping
ratio or pass/fail performance target is introduced.

This is a short diagnostic, not a full H1 publication or evidence of a runtime
optimization. Retain all slow cases, including zero-group controls. Record
observed CPU throttling and order variation; avoid claims of small gains.
Separate output construction, cache lifetime and remaining VM costs. No
PCRE2 engine is linked or invoked. The benchmark package's unresolved
capability metadata is a release limitation, not a passed certificate.

## Instruction and allocation profiles

Retain separate 8 KiB one-case profiles for indices 5580, 21464 and 50273.
Callgrind collects only profiled_search and its callees; use exclusive
instruction counts for categories, never sum overlapping inclusive costs.
Preparation, oracle checks and caller destruction of returned output are
outside that boundary. DHAT collects the process; filter allocation points
by a frame chain containing profiled_search to exclude preparation.

Record exact profiler binary/settings/tool identity and whether source-line
DWARF survived stripping. Function-level profiles without DWARF remain
function-level evidence. Distinguish total allocated blocks/bytes from live
memory and native wall-clock time. Retain zero-group allocation controls,
raw trace hashes and the complete ordinary output checks. These measurements
identify separate capture churn and look-interpreter work; they do not claim
a released optimization, a fixed performance verdict or a capability pass.
