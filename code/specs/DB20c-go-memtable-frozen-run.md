# DB20c — Freeze a versioned memtable as an immutable ordered run

Add a freeze operation to the versioned memtable. Under its single mutable
owner, capture the skip list in canonical internal-key order. Keep each
currently stored record, including deletion markers, version zero, and both
kinds at the same sequence. An exact-key replacement contributes one record.
A frozen run remains stable across subsequent edits to the source. Empty and
zero-value sources produce an empty run.

A frozen run exposes its length and an indexed entry read. Each returned
entry contains detached canonical internal-key bytes and detached value bytes.
Neither an index read nor copying a frozen handle changes the run. An invalid
index returns a zero entry and reports absence. Frozen handles support parallel
readers. Mutable access retains the existing caller serialization contract.

Use the source records' ownership contract to capture the ordered index. The
mutable table creates a fresh encoded key and value on each successful insert
or replacement. The frozen run can retain those immutable bytes internally
while each exported entry read returns copies. Reader lifetime and on-disk
publication are separate contracts.

Check the exact ordered records against an independent version model, including
prefix and arbitrary-byte keys, empty values, deletion markers, maximum
sequence and duplicate replacement. Freeze before and after changes, mutate
each returned slice, then check both captured views and point reads from the
source. Check parallel frozen readers while the source owner changes its own
index. Run coverage, exhaustive bounds, portable traces, fuzzing, race, vet,
named negative controls, Linux/386, Windows compile and actual dependency-graph
qualification.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20841
