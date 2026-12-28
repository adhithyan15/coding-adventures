# DS-TS-DISJOINT-SET: TypeScript Disjoint Set

## Purpose

Provide a small, reusable TypeScript disjoint-set (union-find) package for
partitioning arbitrary JavaScript values into equivalence classes. This is a
standalone data structure; graph algorithms may adopt it in a separate change.

## Public API

The package `@coding-adventures/disjoint-set` exports:

- `DisjointSet<T>` constructed from an `Iterable<T>`.
- `find(element): T`, returning the representative of the element's current
  component.
- `union(left, right): boolean`, returning `true` only when two previously
  separate components were joined.
- `connected(left, right): boolean`.
- `componentCount(): number`.
- `sizeOf(element): number`.
- `UnknownElementError`, a typed error with the unknown value in `element`.

The input iterable is consumed once. Repeated input values are deduplicated
according to JavaScript `Map` key equality (SameValueZero). An empty iterable is
valid and produces zero components. `union(x, x)` and any union between values
already in one component are no-ops that return `false`.

Every query or update that takes an element validates that it was in the
constructor input. Unknown values throw `UnknownElementError`. `union` validates
both inputs before changing component membership. `undefined`, `NaN`, both
spellings of zero, primitives, and object references are valid elements. Object
keys follow identity, not structural equality. `NaN` equals itself and `+0`
and `-0` denote the same key, matching the backing `Map`.

## Representation and costs

The implementation stores each element's parent and stores sizes for component
roots. `find` uses path compression. `union` uses union by size and updates the
component count only after a successful merge. For `n` initialized elements and
`m` operations, the standard amortized bound is `O(m α(n))`, where `α` is the
inverse Ackermann function; initialization is `O(n)` time and space. A single
operation can traverse `O(log n)` parent links before compression because
union-by-size at least doubles the smaller tree at each increase in depth.

The class is mutable and synchronous. It makes no thread-safety, persistence,
rollback, iteration-order, or cross-process identity guarantee. The API does
not expose representatives as a canonical or stable identifier: a merge can
change which root a component returns.

## Validation

Tests use an independent partition model and cover exhaustive short union
histories, seeded long operation replays, and deterministic byte-driven fuzz
sequences. Model-based replays check component counts, sizes, connectivity, and
returned merge status after each operation. Dedicated tests check
unknown-element errors and verify invalid operations leave component membership
unchanged. A negative-control case proves the model distinguishes a
deliberately broken always-merge replay.
Boundary cases include empty and duplicate input, unknown values, `NaN`, signed
zero, `undefined`, and distinct object references. Coverage must exceed 80%.

A fresh packed-package consumer must install the generated tarball and compile
an ESM TypeScript consumer with strict `NodeNext` resolution. No graph package
or graph integration is part of this deliverable.
