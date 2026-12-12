# DB22zi Compose checked LevelDB version recovery

Add Go `storage-leveldb-version-recovery`. One admitted manifest
record should advance recovered scalar metadata, live file lists,
and compaction pointers together. Readers can keep earlier versions
while a recovery owner builds a successor.

```go
type State struct { /* private immutable projections */ }
type Snapshot struct {
    Counters           storageleveldbversionscalars.Counters
    Files              storageleveldbfileversion.Version
    CompactionPointers storageleveldbcompactionpointers.Pointers
}

func New(comparatorName string) State
func (state State) Apply(edit storageleveldbversionedit.Edit) (State, error)
func (state State) Finish() (Snapshot, error)
```

New uses the qualified scalar constructor. The initial file version
and pointer snapshot are empty. Accept empty edits on a configured state.
Apply first validates scalar metadata, then prepares the file patch,
applies it to the current version, and applies compaction declarations
in their record order. Return the first exact error from these steps
and the original state when any step refuses. Any earlier local effects
from a refused edit must remain unavailable through later Finish or
branches. Copying State supports independent branches.

Finish delegates required field checks and precedence to the scalar
accumulator and returns the zero Snapshot on refusal. Success captures
the raw recovered counters and immutable file and pointer values. The
same State remains usable for further edits. Returned values and inputs
can be changed by their callers after return without changing a retained
State or Snapshot. Input storage must remain stable during Apply.

Each accepted edit must establish a valid checked file version. A
manifest that temporarily has overlapping resident files above level
zero is refused at that edit, even if a later deletion would remove the
overlap. Original LevelDB 1.23 applies all such edits in one Builder
during Recover and may accept the final layout. Include both the
three-edit overlapping history and a valid atomic file replacement
in the conformance corpus. The returned scalars are the raw manifest
values. Runtime allocator advancement and held-file replay are later
adapters.

Use original LevelDB 1.23 as the differential reference for legal
prefixes of real manifest histories. Cover scalar counter replacement,
file relocation and order, compaction-pointer overwrite and exact
wire bytes, and unrelated empty records. Use a checked model for
mixed-error precedence, omissions, overlap, old retained snapshots,
caller-owned keys and parallel branches. Run bounds, guidance fuzz,
race, named controls, actual i386, Windows compilation and exact
dependency plans.

[Scalar recovery](DB22z-go-leveldb-version-scalars.md)
[Checked version edits](DB22zg-go-leveldb-version-apply.md)
[Compaction pointers](DB22zh-go-leveldb-compaction-pointers.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
