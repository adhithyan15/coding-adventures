# DB22zk Let Go log replay stop at a rejecting report

Extend `storage-leveldb-log-replay-stream` with an initial-zero
constructor for a report callback that may return an error.

```go
func NewWithReportPolicy(reader io.ReaderAt, fileSize int64, maxRecordBytes int,
    report func(Report) error) (Reader, error)
```

Use the same validation and physical replay as New. A nil callback
continues without reporting. A callback returning nil admits the
report and continues with the existing report order, filters,
record emission and source reads. A non-nil callback error
immediately stops the current Next before further callbacks,
reads or record delivery. Return the exact error and a zero Record
and false. The error is sticky. Offset identifies the refused
report's offset. Callers keep the source stable and do not reenter
the reader from its callback.

Keep New and NewAt and their existing void callbacks compatible.
Compatible replay can observe the original sequence of reports and
resume following corruption. The new constructor is for consumers
that need to stop before another source block can be touched. This
slice qualifies the stream API. Manifest replay will opt in in a
subsequent consumer change.

Qualify exact report order and stop position for each physical and
logical kind, multiple reports at one frame, a logical drop beside
a complete record, report filters, typed callback/source errors
and idempotent sticky Next. Reproduce one CRC refusal in the first
block followed by an independent I/O failure. Verify only one
block read with the rejecting callback and byte-for-byte native
LevelDB parity with the admitting policy. Run native tests, race,
i386, Windows compile, guided fuzz, named controls and exact
affected package plans.

[Manifest backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
