# DB22zo Qualify LevelDB WAL operation sequence spans

Add Go `storage-leveldb-sequence-span`, a pure checked transition
from a decoded WAL record's first sequence and operation count to the
inclusive sequence span of the operations it could apply.

```go
type Span struct {
    First uint64
    Last uint64
    Present bool
}
func Admit(first uint64, operations uint64) (Span, error)
```

Use the existing checked LevelDB internal-key MaxSequence constant.
Check first against that 56-bit ceiling before examining the count.
On invalid first return zero Span and ErrFirstSequence. A valid first
with zero operations returns the zero Span and no error. No operation
means no sequence advancement, including a first sequence of zero.
For nonzero count, reject a final sequence outside the ceiling
with zero Span and ErrSequenceSpan. Check by subtraction before
adding. Otherwise return a present inclusive span preserving the
exact first sequence. This is allocation-free, has fixed execution
work and does not retain or apply operations.

Compare nonempty sequence spans with original LevelDB 1.23 WAL
recovery output. Empty batches have no checked advancement.
Qualify this policy separately from native arithmetic that computes
first plus count minus one for all counts. Check every boundary
near zero and the 56-bit ceiling, full-width operations, exact
refusal priority, and the maximum admitted span. Use independently
derived wide arithmetic, property tests, guided fuzz, named controls,
race, actual i386, Windows compilation and exact dependency plans.

[WriteBatch decode](DB22zn-go-leveldb-write-batch-decode.md)
[Internal keys](DB22za-go-leveldb-internal-key.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
