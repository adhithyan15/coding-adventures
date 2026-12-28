# Go graph representation constructor contract verification

## Source and decision

This item is stacked on reviewed durable
`warehouse/go-graph-cycle-depth-edge-order-restack@d7fb37a5872011a97aa79469b3141aa7dc8591b8`.
Main was `466d81d8cd033a57afad711bd3c98a837e942e37` at selection.
The `d6cee914..466d81d8` main advance has no changes under the Go graph
package, data-structures backlog or this item's new spec/receipt paths.

The source audit found an open string `GraphRepr`, an empty-list default,
non-list matrix branches across public methods and algorithms, and a
`NewConcurrentGraph` wrapper that calls `New`. Unknown strings thus already
use matrix storage, while `Repr()` reports the unknown string. Existing
package callers used the two named constants and did not establish a
rejection contract. Python and TypeScript ports also select list explicitly
and take non-list branches for matrix storage, but this Go API choice does not
change their contracts. The legacy Go constructors and their signatures are
preserved. New callers can use the additive `NewChecked`, which accepts `""`
as a list alias and the two named representations and returns nil plus an
error wrapping `ErrInvalidGraphRepr` for any other string.

## Bounded verification

- A table checks the empty alias, each constant, an ASCII typo, and a Unicode
  unknown string. It exercises node and edge operations, list/matrix storage
  invariants, `Repr()`, `errors.Is`, and both legacy constructors.
- `FuzzGraphReprConstructors` replays byte strings of at most 32 bytes,
  including empty, both constants, unknown ASCII, NUL and Unicode seeds.
  Inputs longer than 32 bytes return without an assertion. Its predicate is
  directly derived from the three accepted values, so the fuzz lane is
  robustness evidence and not an independent proof of all strings.
- A separate external Go module with a local `replace` imports the public
  package. It checks all three accepted classes and one typo, including
  edge operations and the legacy concurrent constructor.
- SAT does not add useful evidence for this small representation-class
  contract. No unbounded proof, hosted CI or registry publication is claimed.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. The focused
table and external module consumer passed. The exact package `BUILD` passed
vet, race-enabled tests at 96.5% statement coverage, build, all existing
replayable fuzz campaigns, and 3,012 executions of the new representation
target (the BUILD budget requests at least 3,000). Existing package
graph-model/fuzz results are regression gates; they are not newly authored
constructor-specific model evidence.
Independent exact-tree correctness and CI-S19 security review are recorded by
the finishing commit trailer after review.

## Subsequent concurrent extension

The later `NewConcurrentGraphChecked` branch shares this constructor policy
and extends the table/fuzz driver with concurrent cases. Its own parallel
write/snapshot, external consumer and full-gate evidence is recorded in the
[concurrent verification receipt](DS-GRAPH-GO-CONCURRENT-REPR-VERIFICATION.md).
The local-gate counts above describe the original `NewChecked` branch.
