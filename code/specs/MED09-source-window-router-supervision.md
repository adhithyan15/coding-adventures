# MED09: source-window router supervision

For research issue #23885, bridge independently supplied source facts to the
actual event windows a caller routes. Whole-document expert membership does not
supply per-window labels, and absence of medication annotations does not establish
absence of observation facts. This is a pure contract, not a new trained router.

The caller supplies original UTF-8 bytes (1..65,536), a closed ordered expert
registry, nonoverlapping source windows, gold expert/byte-span/quote facts, and
which experts have complete annotations for this source. Bound windows to 512,
facts to 4,096 and experts to 32. Source and window identities are caller-owned;
this layer must validate byte bounds and UTF-8 boundaries, not resegment text or
inherit heading semantics. Eligible windows contain at most 128 source bytes;
blocked windows remain explicit. Every fact must fit exactly one window; reject
unassigned/cross-window spans rather than silently teaching false negatives.

Bind each output to its exact ordered expert registry. Metrics reject swapped or
substituted registry identities. Output each window's source text,
per-expert true/false/unknown labels, fact counts
and eligibility. True follows from independently provided facts, false only from
an explicit completeness declaration, and unknown is masked in a numerical
trainer. All blocked-window labels are unknown; their gold counts remain available
for pipeline coverage accounting. Completeness is an annotation claim supplied by
the caller, not a proof of clinical truth. Annotated facts are not model predictions.

Report per-expert supervised window TP/FP/FN, unknown selections, blocked selections
and routed gold-frame counts against ALL supplied gold facts. A blocked fact is an
end-to-end miss, not a router-only false negative; report eligible-frame coverage
separately. Do not conflate successful dispatch with extraction correctness. Reject
unknown experts, duplicates, malformed booleans/counts and mismatched prediction
lengths before metrics. Completeness and selected-label tuple lengths must not
exceed the registry length, checked before set allocation. Metrics operate on one
note: at most 512 windows and 4,096 total reference facts; a caller aggregates
per-note counts rather than passing a whole dataset as one note. Predictions are explicit expert-name sets; scores and
threshold selection belong to a separately qualified numerical application.

No filesystem, network, process, clock, randomness, numerical dependency, native
adapter or implicit model access. Tests use explicit values, UTF-8/non-ASCII spans,
blocked and partially annotated sources, hostile bounds and dispatch counterexamples.
The follow-up application must hash-pin corpora, use TRAIN-only source labels for
training, preserve heldout splits and qualify actual model/optimizer/checkpoints.
No new experiment, TEST opening, accepted-weight change, clinical validation or
promotion is established by this component. Capabilities are empty because source
bytes and predictions are supplied explicitly, not because host access is concealed.
