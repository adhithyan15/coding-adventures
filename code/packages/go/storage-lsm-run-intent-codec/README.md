# storage-lsm-run-intent-codec

This package encodes one complete, bounded temporary-run operation transcript
inside one DBRF v1 frame. The inner `DBRI` type tag and version identify this
payload family; DBRF's CRC-32C only detects accidental changes. Neither layer
authenticates a source or proves persistence, physical run identity, or cleanup
authority.

```go
frame, err := storagelsmrunintentcodec.EncodeTranscript(events,
    storagelsmrunintentcodec.Limits{
        MaxBytes: 65_536, MaxEvents: 2_047, MaxOperations: 1_024,
    })
events, err = storagelsmrunintentcodec.DecodeTranscript(frame, limits)
```

The format has a 16-byte inner header and fixed 32-byte records. One DBRF
frame holds at most 2,047 events and 65,536 total bytes. `MaxBytes` includes
the outer 16-byte DBRF overhead; zero event/operation limits are valid caps.
Decode accepts exactly one complete frame and returns detached values. Any
refusal returns nil output, never a valid prefix. The input slice must remain
stable for the duration of each call.

The codec validates canonical wire fields and resource limits. It does not
pair operations or infer order; pass decoded values to
`storage-lsm-run-intent-replay` for semantic validation. This is a complete
transcript envelope, not an appendable journal, durable storage format,
filesystem adapter, or host cleanup plan. Callers must bound the encoded input
before retaining it and must treat integrity as distinct from semantic
validity.

Run `sh BUILD` from this directory. `BUILD_windows` contains the same command
list for Windows CI; compile-only cross-platform evidence is separate from
running that script on a non-Windows host.
