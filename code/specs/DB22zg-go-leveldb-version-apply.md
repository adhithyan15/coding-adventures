# DB22zg Apply a file patch to a LevelDB version

Add Go `storage-leveldb-version-apply`. Compose a checked immutable
file version, a detached VersionEdit file patch and the existing
ordered level snapshots. The caller can publish the returned version
after separately qualifying scalar counters and durability.

```go
func Apply(base storageleveldbfileversion.Version,
    patch storageleveldbversionfileedit.Patch) (storageleveldbfileversion.Version, error)
```

Refuse an unconfigured base with `ErrUnconfiguredBase`. A zero or
empty patch applied to a configured version preserves it. Apply all
deletions first. Delete a file only when both its number and level
match an active declaration. A deletion without that exact active
pair is harmless.

Apply additions in their patch order. An addition whose number is
already live after earlier patch decisions returns
`ErrDuplicateLiveFile`. If the number identified a file deleted
from the base in this patch, allow a move to another level only
when size and both wire boundaries match the deleted file exactly.
A same-level replacement returns `ErrSameLevelFileReuse`.
A different-level re-add with changed size or boundaries returns
`ErrInvalidFileMove`. A number absent from the base has no move
precondition. Issuance history from earlier versions is a separate
allocator concern.

Build the changed level snapshots from the final candidate files.
Verify their checked level ordering and overlap in ascending level
order, then assemble the checked seven-level version and its index.
Reuse unaffected level snapshots. Preserve the exact lower errors
from level and version assembly. Every refusal returns the original
base and exposes no partial version. Both base and patch remain
shareable without mutation.

Compare legal add, delete and same-table move histories with
original LevelDB 1.23. Verify present and absent deletes, changed
boundaries, repeated adds, same-level reuse, late upper-level
overlap, simultaneous cross-level moves, and old/new readers.
Exercise model histories, fuzz, race, deliberate controls, actual
i386, Windows compilation and exact dependency plans.

[Prepared file patches](DB22zd-go-leveldb-version-file-edit.md)
[Immutable file versions](DB22ze-go-leveldb-file-version.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
