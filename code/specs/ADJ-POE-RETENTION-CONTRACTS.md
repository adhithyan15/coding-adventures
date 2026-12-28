# Pool of Experts rehearsal and retention contracts

Publish the reusable cycle4 contracts from issue23823 independently of model
weights, host paths and the still-unqualified full trainer/finisher.

The sampler receives explicit trusted permutation and repeated-draw callbacks.
It must cover each old/new row once before rehearsal, report any alignment repeat
slots as real repeated draws, then cycle batches: accepted positive, accepted
positive, accepted negative, new positive, new negative. No pool may be empty;
no row may be dropped or counted as a new unique example twice. Validate callback
outputs and bound row/draw allocations. Production50,000 rows/8,000 updates at
batch32 have16 alignment repeats,256,000 draws and complete coverage at1,563.

Retention compares aligned positive F1 and four explicit negative populations:
old all, fresh all, old clinical, fresh clinical. Every required negative count
must be nonzero and match its parent; each false-positive-note rate must be
within one percentage point of parent. Denied/query facts remain positive frames,
not empty negatives. A routing success cannot substitute for direct abstention.
Use exact rational rate comparisons at the boundary, reject NaN and bad counts.

The core has no ambient random seed or host effect. Callers own and record their
RNG/callback and source/model identities. This stdlib port preserves population
and rehearsal semantics, but does not claim NumPy-bit-identical draw order or
resume compatibility with a frozen historical run. No model is launched or
promoted. CI installs no numerical packages. Tests enumerate full production
coverage, tail pool membership, callback corruption and fail-closed gates.
