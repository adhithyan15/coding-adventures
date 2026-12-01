# DB05e4c10c3g7c3f1 — Read the bound physical checkpoint frame

Separate the existing checkpoint-bank reader's physical envelope from the
checkpoint codec. Read the exact stored fragments once, bind their length
and trailing checksum value to the authority, and return their owned bytes.
A later reader can apply the appropriate FTLC version and codec to those
bytes. The existing direct bank readers keep their current behavior.

## Native boundary

Add one entry point to `ftl-checkpoint-bank-reader`.

```go
type VersionedFrame struct {
    Authority ftlcheckpointbankauthority.Record
    PredecessorGeneration uint64
    PredecessorLeadErases uint64
    Bytes []byte
}

func ReadVersionedFrame(layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ReadPage, declaredLength func([]byte) (int64, error)) (VersionedFrame, bool, error)
```

Share the existing physical reservation, first-fragment observation,
authority inspection, exact bank/length checks, remaining fragment reads,
unpacking and authority-trailer binding. `ReadVersionedFrame` uses the
existing versioned authority reader and returns both predecessor fields.
The existing `Read` keeps its original authority decoding. The existing
`ReadVersioned` keeps its existing versioned authority decoding. Their
original FTLC declaration, decode and mixed-watermark checks stay intact.

Initial layout refusal comes first, then the existing nil-read check.
The new API returns `ErrNilDeclaredLength` for a nil declaration callback
after those checks and before reading. Inspect the first fragment once.
On a committed first fragment pass its detached payload to the declaration
callback once. Use the returned length for the normal reservation and
authority path. Callback refusal returns its exact error. Media read
order and authority/fragments refusal precedence remain exact. A missing
committed first fragment or authority returns the zero frame and false,
with nil error. Every refusal returns zero frame and false.

On success, the caller owns `Bytes`. The callback can reuse its read
buffer between reads. The returned bytes are independent of the temporary
prefix passed to the length callback. The later codec owns its header,
computed CRC, typed records, and owner checks. This function compares the
stored trailer value with the binding and preserves the exact bytes.

## Evidence

Replay the current direct reader suites for legacy and versioned authority
in both orientations. Verify unchanged read counts and exact error order.
Add independently assembled bound raw bytes using a declaration callback,
reused buffers, several fragment counts, absent and invalid envelopes,
length and checksum refusal, and injected read and declaration errors.
Check that the raw bytes can carry an undecoded FTLC version while the old
direct reader keeps its previous exact version refusal. Keep named controls
for skipping the authority trailer check and consulting a later coordinate
after an earlier refusal. Run both recipes, offline tidy, native race/vet,
100,000 guided inputs, Linux/386, Windows AMD64 compilation, and the existing
Go consumer suites. Keep the package's build and module graph intact.
