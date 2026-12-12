# Go witnessed WAL checkpoint advance

`Advance` moves a Ready checkpoint only after the outgoing epoch's complete
physical WAL has passed witnessed recovery admission and redo. It preserves the
replay receipt and any reconstructed Commit, then writes Resetting with the
last admitted physical rank, including a trailing witness. Only after that
publication does it delegate the authorized clear and Ready publication to the
existing checkpoint advance operation.

The caller must hold a stable exclusive device interval for the entire call.
A Resetting checkpoint resumes the existing clear at the same epoch without
replaying the old WAL. Ready-at-target returns the existing confirmed slot
receipt; invalid or out-of-order targets do not authorize effects.

Run `go test -count=1 ./... -cover`, `go test -race -count=1 ./...`, and
`go vet ./...`. Retained tests include ordinary and witnessed WAL histories,
physical barriers, restart behavior, and coverage-guided WAL input.
