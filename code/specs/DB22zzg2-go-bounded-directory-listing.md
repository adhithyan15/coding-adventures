# DB22zzg2 Collect a bounded directory stream

Add one portable streaming collector that borrows an opener callback and owns a
single directory stream for one call. The stream supplies `ReadDir(n)` and
`Close`. The collector requests only positive bounded batches, stores no more
than the admitted raw-entry count plus the one overflow probe, and does not
preallocate from the caller's cap. It returns detached names sorted in lexical
order after clean EOF and successful close. Exact duplicate names remain
present. The package assigns no LevelDB meaning to the strings.

A strict zero count still opens the stream and reads one entry to distinguish
an empty directory from overflow. An exact-cap directory performs a final
positive read for the exhaustion result. Count arithmetic does not compute a
potentially overflowing `cap + 1`. If the source returns more entries than the
positive request, the collector fails closed with a protocol error before
inspecting returned entries. The hard count bound assumes the stream honors
its requested batch size. The package bounds entry count, not individual name
byte lengths, which remain a source/caller constraint.

Error order is nil opener, open refusal, nil stream, oversized batch protocol
refusal, non-EOF raw read error, nil admitted entry, count overflow, empty
non-EOF progress, then close refusal. A non-EOF raw read error wins over any
entries returned alongside it; exact `io.EOF` may accompany the final entries,
which are processed before successful exhaustion. On a batch overflow, only
admitted entries are inspected. The first over-cap entry triggers the count
refusal without calling its `Name` method, even if that entry is nil. A stream
returned alongside an open error is closed once while the exact open error
remains primary. An acquired stream is always closed once. A prior refusal
wins over a close error, and a close error after otherwise successful EOF
withholds all names. Close runs through deferred ownership cleanup if the
stream's ReadDir or an admitted entry's Name method panics.

The caller retains control of the path/root and supplies the callback, so this
package adds no filesystem capability. Existing all-at-once directory APIs
remain unchanged; callers must use a stream source that respects positive
batch sizes to receive the hard entry bound.

Maintained tests cover exact and zero caps, one-entry overflow without probing
that entry's name, duplicate sorting, detached output, typed-nil stream and
entry values, partial entries with EOF, raw errors, oversized batches with a
raw error, no progress, callback panics, and all close-error precedence. A
bounded fuzz model checks sorted output, exact duplicate preservation, raw
count refusal, and positive bounded requests. Named controls remove the
positive request, inspect an overflow entry, publish names after close
refusal, or suppress the protocol check.
