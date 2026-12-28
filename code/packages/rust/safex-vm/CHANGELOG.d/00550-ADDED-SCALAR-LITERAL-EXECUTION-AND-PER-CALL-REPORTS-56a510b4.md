### Added - scalar literal execution and per-call reports

Connected explicit prepared K1 plans to portable scalar execution. Backend
support is independently derived from the owning plan; required native execution
remains unavailable. Existing compilation and preparation retain reference
selection, with no default runtime behavior change.

Added per-call typed outcomes, logical usage after failures and actual executor
entry reports. Preserved input/output admission, modeled workspace, live-thread
checks and decode-before-work ordering. Finite event-model tests, exhaustive
small-domain cases, budget cross-products and injected charge/end/live-check
faults test equivalence and test sensitivity. No SIMD, GPU, general proof or
performance improvement is claimed.
