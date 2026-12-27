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
