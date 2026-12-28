# Router paging bridge: scoped engineering contract

This new epoch is a resource-injected final-evaluation application component,
not another model experiment, clinical demo or FULL launch qualification. It
bridges an already selected ordered router registry to exactly registered expert
artifacts. The caller supplies an immutable chunk reader, byte-to-model loader,
model disposer and inference operation. There is no filesystem, SDK, default
backend, clock, model discovery, threshold selection or training here.

The cache has at most ONE resident decoded expert. Before loading another expert,
it relinquishes the previous model. It verifies all closed artifact parts before
calling the loader; a corruption or loader failure leaves no resident replacement.
The disposer is an explicit backend obligation: clearing a Python reference alone
is not proof that accelerator/native memory was released. No retry/fallback is
performed. The core records verified payload bytes, successful loads, hits and
actual prior-resident evictions; resource latency/RSS needs a separately supplied
measurement harness.

Every route selection must use an exact registered expert ID, no duplicates, and
must be bounded by the ordered registry before iteration. Unknown expert or stale
registry identities fail before any read. A frozen descriptor joins the ordered
expert ID with immutable artifact metadata; no provider-native resource names are
selected from model output. The provider must attenuate these logical parts to its
own explicit grants. Hash verification establishes byte integrity, not trust or
clinical interpretation.

Inference receives only the loaded model and bounded UTF-8 source bytes. Its raw
output is retained with expert/artifact identity; interpretation, source-byte quote
validation, scope filtering and identical literal grounding are qualified final
adapter obligations. A fake callback fixture proves ordering/paging/corruption
control, not actual expert accuracy or the deployment p95/RSS/browser gates.

Existing R1 protocol/data/order remain unchanged. No fresh DEV/TEST is scored by
this component qualification. Actual runtime-source pinning and real expert
inference must be independently reviewed before a full R1 finisher uses it.
