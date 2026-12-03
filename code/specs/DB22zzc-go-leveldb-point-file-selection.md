# DB22zzc Select LevelDB file candidates in original point-read order

Add Go `storage-leveldb-point-file-selection`. Plan which
manifest files to try for one user key and snapshot, leaving
table ownership and record visibility to their adapters.

```go
func Select(version storageleveldbfileversion.Version,
    user []byte, snapshot uint64) ([]storageleveldbfilerange.Metadata, error)
```

Refuse the unconfigured version with ErrUnconfiguredVersion.
Encode one checked LevelDB internal probe at the snapshot with
value kind; preserve its original refusal. Return nil on any
refusal and nil for a configured query with no candidates.

For level zero, inspect all admitted files using inclusive
bytewise user bounds. Return matching files sorted by descending
file number. For levels one through six, process levels in order.
Binary search each immutable level for the first file whose
largest internal key compares at least equal to the probe.
Admit that file only when its smallest user key is at most the
requested user key. Keep at most one file from each such level.
Use the allocation-free file range comparison helpers.
Return detached scalar metadata in the resulting visit order.
Borrow the user bytes and input snapshot without changing them.
This operation performs no filesystem access.

Match actual original LevelDB Version::Get candidate effects
using stable empty physical tables with admitted manifest bounds.
Cover overlapping level zero, newest-number order, the same user
spanning disjoint internal ranges, binary-search boundaries,
gaps, empty levels, unconfigured input and snapshot overflow.
Verify returned identity and size, detached outputs, ordering
and logarithmic observations in levels one through six.
Maintain fuzz, named controls, race, actual i386, Windows build
and exact dependency plans.

[File key probes](DB22zzb-go-leveldb-file-range-probes.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
