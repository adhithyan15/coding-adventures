# PLC01 — `rendezvous-hash`

Parent: [PRN00](PRN00-composable-print-stack.md). Sibling of
[PLC00](PLC00-consistent-hash-ring.md). Status: **build**, milestone 3.

## Purpose and layer

Highest-random-weight placement: every member scores every key; the ranking is a
preference list, also usable as a failover order. Exactly minimal movement and
no table. `O(members)` per lookup, ideal for tens of members.

## API

```rust
pub struct MemberId(pub u32);
pub struct Member { pub id: MemberId, pub weight: u16 }    // weight 0: never chosen
pub const MAX_TOTAL_WEIGHT: u32 = 4096;
pub fn choose<H: Fn(&[u8]) -> u64>(hash: &H, key: &[u8], members: &[Member])
    -> Result<Option<MemberId>, RankError>;
pub fn rank<H: Fn(&[u8]) -> u64>(hash: &H, key: &[u8], members: &[Member], out: &mut Vec<MemberId>)
    -> Result<(), RankError>;
pub enum RankError { DuplicateMember, TotalWeightExceeded }
```

A member's score is the maximum of `hash(key_len_le32 || key || member_le32 ||
replica_le32)` over `replica in 0..weight`. Higher wins; ties go to the smaller
id. With independent uniform hashes, member `i` wins with probability
`weight_i / total`, so weighting is exact with integers only; no floating point
or logarithm is needed. The length prefix keeps distinct (key, member) pairs
from encoding to the same bytes.

## Build facts

`no_std + alloc`, `#![forbid(unsafe_code)]`, no dependencies (tests use
`hash-functions`). `required_capabilities.json`: `[]`. No fake. Lookup costs
`O(total weight)` hashes.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| RH-P1 | the answer does not depend on member slice order | tie broken by position |
| RH-P2 | removing a member changes `choose` only for keys it held; the relative order of the others is unchanged | score depends on member count |
| RH-P3 | raising a weight moves keys only to that member | replicas renumbered |
| RH-P4 | `rank` is a permutation of the positive-weight members and starts with `choose` | drops the last |
| RH-P5 | fixed corpus of 100,000 keys, weights 1:2:5, SipHash: each share within 5% of its weight fraction | weight ignored |

E4: random member sets and keys against a sort-based model, 100,000. Hostile:
duplicate ids, all weights 0 (`None`), total weight over the limit (error before
any hashing), empty key, huge key. E5: the maximum-and-tie selection is a
Warrant candidate. Coverage 95%.
