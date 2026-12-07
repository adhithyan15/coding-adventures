# DB22z Recover LevelDB manifest scalar metadata

Add independent Go `storage-leveldb-version-scalars` over the
verified DB22 VersionEdit decoder. Keep immutable scalar state
for replaying one stream of decoded manifest records. Refer to
LevelDB 1.23 `VersionSet::Recover` at
`99b3c03b3284f5886f9ef9a4ef703d57373e61be`.

```go
func New(expectedComparator string) Accumulator
func (a Accumulator) Apply(edit storageleveldbversionedit.Edit) (Accumulator, error)
func (a Accumulator) Finish() (Counters, error)
```

`Counters` contains the exact unsigned `NextFileNumber`,
`LogNumber`, `PrevLogNumber` and `LastSequence` from the manifest.
The accumulator has a configured zero-history state from `New`.
Copies can form independent branches. A zero unconfigured
accumulator refuses apply and finish with `ErrUnconfigured`.

For each decoded edit, compare any present comparator field to
the exact supplied comparator name. A nonmatching comparator
refuses with `ErrComparatorMismatch` and returns the original
accumulator. No fields advance on refusal. Matching or absent
comparators permit the transition. Each present scalar field
then replaces its predecessor. Presence is distinct from a
value of zero. Absent fields and decoded file/compaction entries
leave scalar state alone. Retain no caller-owned edit bytes.

`Finish` returns the zero counters and the first missing-field
error in LevelDB's order, `ErrMissingNextFileNumber`,
`ErrMissingLogNumber`, then `ErrMissingLastSequence`. A missing
previous-log field defaults to zero. A missing comparator is
permitted. Finishing preserves the state and its branchability.
Preserve exact uint64 values, including the maximum. These are
the raw manifest counters before file number allocation or
subsequent sequence admission. File sets, key ordering,
compaction state and allocator policy are separate slices.

Compare last-declaration precedence and incomplete manifests
with original LevelDB 1.23 recovery over real temporary
manifests. Enumerate all presence masks, multiple edit orders,
empty edits, split metadata, identical and mismatched comparator
bytes, full-width endpoints and detached branch behavior. Use
an independent transition model with guided histories, a named
mutation for missing-field precedence or mismatch atomicity,
race, actual i386, Windows compilation and exact build plans.

[Manifest replay](DB22x-go-leveldb-manifest-replay.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
