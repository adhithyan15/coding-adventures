# TypeScript graph object-label edge identity verification

## Contract

This change follows the contract in
[DT00 TypeScript object-node identity](DT00-typescript-object-node-identity.md):
node identity follows JavaScript `Map` equality, while `compareNodes` supplies
ordering only. Distinct references with equal JSON text remain distinct nodes;
undirected edge properties belong to the pair of node identities.

## Source and implementation

The candidate is based on live main
`0e2a2ffcb5bbdf3e8ff7cf48fc133fdb903ae2d9` in an isolated `/dev/shm` clone.
The adjacency-list representation now visits each pair once by node-registration
order and orders neighbor visits to match matrix row/column ties. Edge-property
storage uses nested maps keyed by the actual endpoint values, symmetrically, so
reverse endpoint queries address the same bag without conflating distinct
objects. Public method signatures are unchanged; the matrix branch is unchanged.

The issue is currently queued by open PR #23953. This receipt does not claim
that its backlog status row has merged; reconcile that row after #23953 lands.

## Verification

- Node 24.22.3: the exact TypeScript graph `BUILD` passed 137/137 tests across
  14 suites. Source-mapped coverage was 98.59% lines, 96.53% branches, and
  100% functions; the package's 95% line and branch gates passed.
- The targeted regression uses distinct object references with identical JSON
  text, checks that both representations return all identity-distinct edges,
  checks endpoint references with strict identity assertions, and checks
  separate branch and self-loop property bags through reverse-order lookup,
  update, property removal, edge removal, and node removal.
- The independent identity-aware model checked all 64 simple four-node edge
  subsets with forward and reversed node registration and edge insertion in
  both representations: 512 built-graph comparisons. Labels are distinct
  references with identical JSON text; expected pairs use reference identity
  and registration order.
- A deterministic byte-history corpus (seed `0x1d3a7`) replayed 256 cases,
  capped at five object labels and ten possible simple edges, against both
  representations.
- The negative control restored the source version from the live-main base.
  It failed the focused enumeration and property tests and both model tests,
  as expected.
- A strict NodeNext consumer (`strict: true`, `skipLibCheck: false`) installed
  local packed graph and disjoint-set tarballs and passed the identity and
  edge-property checks in both representations.

The finite K4 model and byte histories check only their stated bounds. A SAT
encoding of the bounded pair relation is feasible, but no solver was run and no
SAT/SMT or general-proof result is claimed. This change has no dedicated PR, hosted-CI, or registry-publication result;
PR #23953 remains open and carries the queued backlog row.
