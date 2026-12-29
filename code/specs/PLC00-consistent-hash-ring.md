# PLC00 — `consistent-hash-ring`

Parent: [PRN00](PRN00-composable-print-stack.md). Siblings:
[PLC01](PLC01-rendezvous-hash.md), [PLC02](PLC02-jump-hash.md),
[PLC03](PLC03-load-aware-choice.md). Status: **build**, milestone 3.

## Purpose and layer

A generic placement primitive: assign keys to members so that adding or removing
a member moves only about `1/n` of the keys. Pure selection; no I/O, clock or
knowledge of what keys and members are.

## API

```rust
pub struct MemberId(pub u32);
pub struct RingLimits { pub max_members: u16, pub points_per_weight: u16, pub max_points: u32 }
pub struct Ring<H: Fn(&[u8]) -> u64> { /* sorted Vec<(u64, MemberId)>, weights */ }
impl<H: Fn(&[u8]) -> u64> Ring<H> {
    pub fn new(hash: H, limits: RingLimits) -> Result<Self, RingError>;
    pub fn add(&mut self, m: MemberId, weight: u16) -> Result<(), RingError>;
    pub fn remove(&mut self, m: MemberId) -> bool;
    pub fn locate(&self, key: &[u8]) -> Option<MemberId>;
    pub fn locate_n(&self, key: &[u8], n: usize, out: &mut Vec<MemberId>);  // distinct, in ring order
    pub fn len(&self) -> usize;
}
pub enum RingError { Duplicate, ZeroWeight, TooManyMembers, TooManyPoints, BadLimits }
```

A member of weight `w` owns `w * points_per_weight` points; point `i` is
`hash(member_le32 || i_le32)`. A key goes to the first point at or after
`hash(key)`, wrapping. Points with equal hash are ordered by member id, so the
ring does not depend on insertion order. Default `points_per_weight` 128.

## Choosing the hash

The hash is injected. Balance depends on its avalanche: use SipHash or a mixed
Murmur from `hash-functions` (passed in by the program); a weak hash on short
sequential inputs clusters points. Keyed SipHash also stops a key supplier from
aiming at one member.

## Build facts

`no_std + alloc`, `#![forbid(unsafe_code)]`, no dependencies (tests use
`hash-functions`). `required_capabilities.json`: `[]`. No fake; hostile hashes
(constant, identity) are test inputs.

Cost: `add`/`remove` `O(P log P)`, `locate` `O(log P)` for `P` points; memory
about 16 bytes per point.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| CR-P1 | same members and weights give the same answers in any insertion order | unstable tie order |
| CR-P2 | removing `m` changes the answer only for keys that were on `m` | rebuilds points from positions |
| CR-P3 | adding `m` moves keys only to `m` | same |
| CR-P4 | with SipHash, 128 points, up to 16 equal members and a fixed corpus of 100,000 keys, the largest share is at most 1.35 times the mean | one point per member |
| CR-P5 | `locate_n` returns `min(n, len)` distinct members, first equal to `locate` | no de-duplication |
| CR-P6 | a key hashing past the last point wraps | returns `None` |

CR-P4 is a deterministic regression bound, not a statistical guarantee. E4:
operation sequences against a naive linear model, 100,000. Hostile: constant
hash, `weight = u16::MAX` (`TooManyPoints`, no huge allocation), empty ring,
`n = usize::MAX`. E5: the wrap-around search is a Warrant candidate over small
rings. Coverage 95%.
