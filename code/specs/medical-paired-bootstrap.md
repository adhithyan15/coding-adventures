# Medical paired semantic/source bootstrap

This stdlib-only package joins an already source-qualified evaluation census by
joint meaning and original source dependencies, then reports paired strict-joint
micro-F1 uncertainty. It does not acquire source data, establish labels, select a
model, run inference or decide a clinical/model promotion.

## Closed inputs and scope

`groups(records)` accepts a tuple of1..20000 dictionaries with exactly `role`,
`id`, `meaning`, and `dependencies`. The three strings have1..256 characters;
`dependencies` is a tuple of at most two distinct bounded source-ID strings.
(role,id) is unique. Meaning identifies independently qualified semantics, not a
row ID or model prediction. Empty legacy references must be assigned conservative
joint-empty task meaning by the caller. The package cannot verify that obligation.

A shared meaning or original source dependency joins records transitively. Thus
single notes A/B and their mixed note AB remain one resampling cluster even when
the mixed semantic tuple differs. Tokens use separate meaning/source namespaces.
Group IDs hash component semantic/source sets; renaming row IDs or reversing input
order does not change the groups. Completeness masks and ontology remain caller
source-qualification responsibilities; missing annotations never imply negatives.

`paired_f1(parent,candidate,labels,*,draw)` accepts matched nonempty tuples, at
most20000 rows; every row is exactly (TP,FP,FN), finite integer0..4096 excluding
booleans; each paired row must have identical gold count TP+FN before any draw;
labels are exact64-character lowercase SHA256 strings. `draw(count,
round_index)` is an explicitly supplied narrow function returning a tuple of
exactly `count` integer cluster indices0..count-1 for each of2000 rounds. No RNG,
clock, filesystem, environment, SDK or native adapter is acquired by the core.
The caller separately pins/qualifies its seed, distribution and provider. Neither
an interface nor shape checking establishes uniform/independent randomness.

Each round resamples clusters with replacement, retaining all paired members.
Report observed candidate-parent micro-F1 delta and sorted bootstrap indices49
and1949 as the95% percentile interval, plus round/group/record counts. Empty both-
sided frame sets score F1=1. The interval sign is expressly not an acceptance gate.
Absent/malformed counts, duplicate records, invalid source tokens, or malformed
provider draws fail closed, with no fallback. Provider exceptions propagate.

## Validation and limits

Exercise transitive mixed-source groups, cross-population semantic collisions,
conservative empty groups, row-order/ID invariance, malformed bounds, shared-source
paired deltas, repeated draws and callback failures. The original R1 application
prospectively specifies stdlib Random seed38611/2000 rounds at its native boundary;
this package does not attest that application, historical source provenance,
clinical independence, full router training or one-shot TEST evaluation.
