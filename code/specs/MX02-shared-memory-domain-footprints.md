# MX02 — Shared logical memory domains

`ComputeGraph::placement_score_with_domains` reports the ordinary placement
score plus a logical buffer footprint for each caller-specified memory domain.
The caller supplies a map from executor IDs to `MemoryDomainId`. Each executor
can belong to at most one domain. Executors with no entry remain visible in the
ordinary per-executor score and do not contribute to any domain. A domain whose
mapped executors have no allocations still has a zero footprint.

A domain groups execution buffers that draw on the same caller-defined
capacity, such as CPU and GPU buffers backed by one memory pool. The group
changes accounting only. Buffer identity remains the pair of executor and
buffer IDs. Ingress references that share one residency count once, while two
live residencies count separately even if they have the same numerical buffer
ID or contain the same tensor.

The domain sum starts with all live ingress buffers. Each Alloc increases the
sum and each Free reduces it at that operation's index. A Transfer leaves the
source allocation live and uses the already allocated destination. Only a
Free removes the source charge. Track the peak of the live sums through the
serialized schedule, along with ingress bytes, final live bytes, and the first
operation reaching the peak. A peak already reached at ingress has no operation
index. Duration annotations and execution dependencies retain their existing
interpretation.

The peak of the coincident sums can be smaller than a sum of independently
timed executor peaks. It can also exceed the separate capacity allowed for
each executor. For example, transferring a 64-byte tensor into a second
64-byte buffer has a 128-byte domain peak while both copies are live. Two
64-byte peaks separated by a Free need only a 64-byte domain peak.

`MemoryDomainScore::check_budgets` takes the caller's available logical bytes
per domain. A missing budget leaves a domain unrestricted, exact equality fits,
and an unknown domain budget is a typed error. Report the first over-budget
domain in numerical ID order. A combined live footprint exceeding the u64
reporting range is a typed domain overflow, even when each executor's own
footprint fits. The existing placement validation and per-executor scoring
rules still apply.

These diagnostics apply to the explicit serial buffer schedule. The application
owns physical memory sharing, scratch space, cache and staging measurements,
concurrent work, and any capacity reservation. The score neither assumes
physical zero-copy transfers nor changes placement.
