# DT00 TypeScript object-node identity

## Scope

This specification defines node identity for
`code/packages/typescript/graph` when generic node labels include objects,
functions, or symbols. It covers edge enumeration and edge-property lookup,
which must preserve the identity semantics already used by JavaScript `Map`.
It does not change the public TypeScript API or define node identity for other
language implementations.

## Identity contract

The graph uses JavaScript `Map` key equality (SameValueZero) for node identity.
Primitive labels follow `Map` equality; object, function, and symbol labels are
identified by their reference identity. Two distinct object references remain
different graph nodes even when `JSON.stringify` produces identical text.
Likewise, two distinct symbols with the same description remain distinct.

`compareNodes` supplies a stable display-order comparison. A comparison result
of zero does not mean that two labels identify the same node. Display strings,
JSON serialization, and other ordering keys must not be used as edge identity.

An undirected edge is identified by its unordered pair of node identities.
Adjacency-list enumeration returns one public weighted edge for every stored
identity pair, including pairs whose node labels have equal display-order
keys. For graphs whose colliding node labels have equal `compareNodes` results,
the adjacency-list and adjacency-matrix representations return the same edge
tuples for the same node registration order and edge set. For distinct labels
whose `compareNodes` results are equal, endpoint orientation follows node
registration order, matching the matrix row/column order. Edge tuples remain
sorted by weight and then by `compareNodes` endpoint order; stable ties retain
the common registration-order traversal. General endpoint orientation for
labels with different comparison keys is unchanged and outside this contract.

Edge properties belong to the same unordered identity pair. Looking up,
updating, removing, or deleting one edge must not affect another edge whose
endpoint labels merely serialize or compare to the same text. Supplying the
endpoints in reverse order addresses the same property bag.

## Verification boundary

The regression model uses distinct object references with identical JSON text,
exhausts all simple edge subsets through four such nodes, and checks both graph
representations. A bounded deterministic byte corpus exercises up to five
same-shaped object labels. These checks establish only the enumerated and
replayed cases; they are not a general proof or SAT result.
