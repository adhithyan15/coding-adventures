# Go WAL witnessed reopen

`Reopen` follows the checkpoint selected from one captured checkpoint snapshot.
The caller must hold a stable exclusive restart interval across every operation.

For Ready, it captures the complete raw WAL reservation once, admits every
physical entry with `storagewalwitnessrecoveryplan.Admit`, and applies redo only
after the entire captured log has passed admission. It retains the selected
checkpoint, any reconstructed Commit, and the lower replay receipt. A replay
error keeps `Ready` and the completed `Replay.LastLSN` zero while preserving the
lower interrupted receipt. The WAL and checkpoint reservations stay unchanged.

For Resetting, `Reopen` delegates to the existing checkpoint `Advance` operation
with the observed epoch. That operation performs its own required captures and
continues the already authorized clear without replaying the old log.

Run `go test -count=1 ./... -cover`, `go test -race -count=1 ./...`, and
`go vet ./...`. Retained deterministic and coverage-guided tests exercise legacy
and witnessed WAL inputs.
