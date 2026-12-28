# Go graph representation constructor contract verification

## Source and decision

This item restacks only the reviewed constructor delta from
`warehouse/go-graph-repr-contract-audit@3121f284aca2a96f8a62a7735fc192b7d2549581`
on final durable graph depth
`warehouse/go-graph-depth-latest-main@f1a7b78b0cd71a067ec640f72e471a32020da3ad`.
Main was `d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8` at selection;
`76d42f0b53e775d20680b85619aabc2d3f9aebf8..d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8`
has no changes under the Go graph package, data-structures backlog or this
item's new spec/receipt paths. The parent graph algorithms and edge-order
implementation remain unchanged.
The restacked `concurrent_graph.go` and fuzz blobs match the reviewed source
at `a7382096` and `57802e2c`. `graph.go` and the table tests add a bounded
error response for arbitrary invalid input after independent security review;
their final blobs are pinned by the finishing commit's exact tree.

The source audit found an open string `GraphRepr`, an empty-list default,
non-list matrix branches across public methods and algorithms, and a
`NewConcurrentGraph` wrapper that calls `New`. Unknown strings thus already
use matrix storage, while `Repr()` reports the unknown string. Existing
package callers used the two named constants and did not establish a
rejection contract. Python and TypeScript ports also select list explicitly
and take non-list branches for matrix storage, but this Go API choice does not
change their contracts. The legacy Go constructors and their signatures are
preserved. New callers can use the additive `NewChecked`, which accepts `""`
as a list alias and the two named representations and returns nil plus the
fixed `ErrInvalidGraphRepr` sentinel for any other string. It does not echo
unbounded caller input into the error.

## Bounded verification

- A table checks the empty alias, each constant, an ASCII typo, and a Unicode
  unknown string. It exercises node and edge operations, list/matrix storage
  invariants, `Repr()`, `errors.Is`, and both legacy constructors. A separate
  65,536-byte control-heavy invalid string asserts a nil graph and the exact
  fixed error identity, without an expanded input copy in the error.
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
replayable fuzz campaigns, and 3,000 executions of the new representation
target. Existing package
graph-model/fuzz results are regression gates; they are not newly authored
constructor-specific model evidence.
Independent correctness and CI-S19 security review passed for the staged
source and verification evidence; the finishing commit identifies the final
reviewed tree.

## Subsequent concurrent extension

The additive `NewConcurrentGraphChecked` restack delegates to this checked
constructor and preserves its fixed, non-echoing error. Its parallel
write/snapshot, external consumer and full-gate evidence is recorded in the
[concurrent verification receipt](DS-GRAPH-GO-CONCURRENT-REPR-VERIFICATION.md).
The local-gate counts above describe the ordinary checked constructor item.
