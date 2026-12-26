# storage-lsm-run-intent-replay

This package classifies a bounded sequence of caller-supplied create and
cleanup intent/result events for temporary LSM runs. It binds every result to
the exact namespace, Store-local run, operation ID, and operation kind that
opened it, then uses the ownership model to produce ordered evidence records.
Callers provide a fresh namespace token for each Store lifetime whenever old
evidence can reappear; the classifier cannot prove token freshness or bind it
to a physical directory.

```go
intent := Event{
	Phase: PhaseIntent, Kind: OperationCreate,
	NamespaceToken: 7, RunID: 1, OperationID: 1,
}
result := intent
result.Phase = PhaseResult
result.Outcome = OutcomeCreated

replayed, err := Replay(7, []Event{intent, result}, Limits{
	MaxEvents: 2, MaxOperations: 1,
})
```

The caller checks `err` before using `replayed.Observations`; a refusal returns
no usable prefix.

An unmatched intent at the end of the transcript is observed conservatively:
create becomes `Unknown` and cleanup becomes `Uncertain`. `FinalizeUnknown`
explicitly closes that operation without claiming a physical result, allowing
the next operation ID to proceed. A later result for the finalized operation
is stale. Callers that receive later evidence must replay the complete
transcript into a fresh call; the package does not mutate prior observations.
Callers keep the input event slice stable until `Replay` returns.

`MaxEvents` bounds the number of fixed-size scalar events scanned and therefore
the linear transcript work. `MaxOperations` bounds admitted intents, model
records, and returned observations. Excluding caller-owned input storage,
Replay uses expected and amortized O(events + operations) work,
O(operations) model and output space, and one pending-operation slot; an
individual map growth may copy existing records during admission. The package
has no byte codec or
variable-size event payload, so it does not define an encoded-byte budget. A
future transport must enforce its own encoded and decoded byte limits. Any
invalid suffix refuses the whole call and returns no usable prefix
observations. `HasPendingTail` describes only whether the supplied transcript
ends at an unfinalized intent. It does not prove a complete physical inventory
or durable evidence.

The package has no journal, filesystem, Store, engine, or cleanup adapter.
Observations are evidence only and do not authorize host deletion.
