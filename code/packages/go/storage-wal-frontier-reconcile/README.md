# WAL frontier reconciliation

`Reconcile` recaptures the three frontier pages at the admitted epoch and compares the selected record with the caller's expected record before making any changes. A mismatch or capture refusal returns a zero report and performs no writes. If all pages agree, it returns the positional selection with `Confirmed` and performs no I/O beyond capture.

For one dissenting page, it encodes the selected record, pads a full page with zeroes, writes only that ordinal through page I/O, and flushes once after all blocks succeed. The report retains the exact write prefix and the barrier acknowledgement state. After a write or flush error, the caller must obtain a fresh durable device view before repeating admission and reconciliation.

The caller holds the documented stable serialized interval across WAL admission and reconciliation. This package does not perform WAL replay or tail clearing.
