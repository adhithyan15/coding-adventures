# MERKLE00: reusable Merkle tree primitive

A hash-agnostic Merkle tree for inclusion proofs: one verified
implementation per language, all byte-compatible. Extracted because MYCIN
hand-rolls truncated-SHA16 Merkle-style hashing inline, and every future
transparency, manifest, and batch-proof use needs the same primitive.
Non-goal: Merkle DAG orchestration (import rewriting, graph traversal)
stays with callers like MYCIN; this package proves membership in ordered
leaf lists only.

## Hash interface

Callers inject the hash function plus its fixed digest size. Requirements:
deterministic, second-preimage resistant at the chosen size. The tree never
selects an algorithm implicitly. Test vectors use SHA-256.

## Construction

- Leaf hash: `H(0x00 || data)`. Node hash: `H(0x01 || left || right)`.
  Domain separation is REQUIRED, not optional: without distinct prefixes,
  a leaf preimage can be reinterpreted as an interior node (second
  preimage). Matches RFC 6962 and Bitcoin practice in shape.
- Odd level: duplicate the last node (Bitcoin/RFC 6962 rule). Rejected
  alternative: promote the odd node up, which complicates proof shapes.
- Empty leaf set: explicit error. No root exists for nothing.
- Single leaf: the root IS the leaf hash (no extra hashing round).

## Inclusion proofs

A proof is the leaf index plus the sibling hash at each level from leaf
to root, each tagged left-or-right. Verification recomputes with the
domain prefixes and compares against the root with plain equality
(hashes are public; no constant-time requirement).

## Depths

Tree height is `ceil(log2(n))` for `n >= 1` leaves; proof length always
equals the height. Implementations must refuse depths that overflow
their counters rather than wrapping silently.

## API surface (all lanes)

- Build from an ordered leaf list; reject empty input typed.
- `root()` returning the root hash bytes.
- `prove(index)` returning the proof or a typed out-of-range refusal.
- `verify(root, leaf, proof)` returning accept/reject, never throwing
  on hostile proof bytes (wrong lengths fail closed). No index needed:
  directions stored in the proof fully determine the recomputation.

## Conformance

All lanes share known-answer vectors: empty rejection, single leaf, and
2/3/5-leaf trees with independently computed roots and one verified
proof each, plus tamper rejection (flipped bit refuses). Vectors live
with the tests; the generator documents its oracle.
