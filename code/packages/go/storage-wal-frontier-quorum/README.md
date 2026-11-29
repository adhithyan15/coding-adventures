# WAL frontier quorum

`Select` decodes three disjoint durable frontier frames and selects a record
only when at least two copies vote for all of its fields. Malformed copies do
not vote. A valid copy for a different requested epoch refuses selection.
The returned three-position mask identifies the exact copies matching the
selected record.

A valid minority is accepted only when it is one generation adjacent and its
commit rank is strictly ordered with the quorum record. Selection is a pure
observation: callers must reconcile all three copies before using the selected
frontier to authorize WAL redo, truncation, or data writes.
