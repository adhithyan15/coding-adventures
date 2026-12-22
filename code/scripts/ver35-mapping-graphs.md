# Symbolic structure supplies no counter values

`ver35_mapping_graphs.validate_mapping_graphs(payload)` re-admits original
immutable ELF bytes through unchanged complete region data and all earlier
bounds. No DTO, parser/backend, evaluator, source/counter provider, version or
limit option. Every raw function remains a distinct context, including duplicate
NameRefs; no semantic function or dummy selection occurs.

A reference tag sets the operator of its **target** expression. A definition
has two operands but no separate operator field. This strict profile requires
all observed target operators to agree, every definition to have an observed
operator and every definition to be reachable from serialized region counter
terms. It refuses missing/conflicting operators, unreachable definitions and
cycles instead of inventing a default subtract operator. Duplicate operand
edges remain correctly accounted for.

The writer minimizes from in-memory Count/FalseCount fields; some region kinds
do not serialize both fields. That is distinct from this stricter profile's
serialized-root requirement. Missing observations cause an explicit refusal;
writer minimization alone does not establish compatibility, and a retained
refusal requires raw/selected-record/producer-context reconciliation.

Reachability and dependency-first ordering use bounded iterative traversal and
Kahn processing, without recursion, path enumeration, arithmetic or evaluation.
Reported direct-counter IDs use sparse storage bounded by actual terms. ID
2^30-1 with one occurrence does not allocate a billion-element array. IDs remain
reported references, unbound to live profile extents or values.

The separate narrow expansion graph requires unique incoming targets, nonempty
target subarrays and no virtual-file cycles. It retains region/source/target
indices and dependency-first file order without propagating counters. Virtual
IDs stay distinct even when they map to the same raw filename; labels never
become graph node identities or granted file authority. Corrected unshifted raw
filename indices/CWD refusal remain unchanged.

Frozen graph records retain operator/dependency tuples, orders, sparse IDs and
expansion edges with the original region view. Fresh descriptions identify
original bytes and bounded graph fields without plaintext names. All previous
byte/population caps still apply; construction/output grows with bounded nodes/
edges rather than candidate fan-out or expanded paths.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_mapping_graphs.py

Independent literal vectors pin operator-target and virtual-ID semantics.
Controls cover duplicate/forward dependencies, absent/conflicting operators,
unreachable/self/multi-node cycles,4096-deep expression and256-file expansion
chains, duplicate/empty expansion targets, repeated filenames/functions, sparse
maximum IDs, actual combined4096-record/prefix/region/graph maxima and immutable
private/closed APIs. No imported-state/limit changes or evaluator hooks (CI-S16).

See [VER35ee](../specs/VER35ee-symbolic-mapping-graph-data.md), #22012 and pinned
[operator reader](https://github.com/rust-lang/llvm-project/blob/0a5579eb649d3634a9c30ac873300cc2944fa070/llvm/lib/ProfileData/Coverage/CoverageMappingReader.cpp#L191),
[minimizer](https://github.com/rust-lang/llvm-project/blob/0a5579eb649d3634a9c30ac873300cc2944fa070/llvm/lib/ProfileData/Coverage/CoverageMappingWriter.cpp#L69)
and [expansion reader](https://github.com/rust-lang/llvm-project/blob/0a5579eb649d3634a9c30ac873300cc2944fa070/llvm/lib/ProfileData/Coverage/CoverageMappingReader.cpp#L440).
Actual values/evaluation, live counter/profile binding, expansion propagation,
MCDC graph/bitmap semantics, dummy/semantic function selection, source spans,
independently complete universes, source/native/SDK/tool/evidence binding,
effects, authenticated origin, capability and eligibility remain unestablished
or unevaluated. No native parser/program, executor/store/provider adoption,
registry/key/account/enrollment/F13 or package qualification operation.
