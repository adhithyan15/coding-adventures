# DB05e4c10c3g7c3f3 — Read one mixed-version checkpoint bank

Read the exact physical bank selected by the caller and return one
typed checkpoint whose terminal mixed sequence matches its authority.
The version-aware physical reader owns reservation, page order,
authority validation, and stored checksum binding. The checkpoint
codec owns the wire formats and final record.

## Native boundary

Add Go `ftl-checkpoint-mixed-bank-reader`.

```go
type Candidate struct {
    Authority ftlcheckpointbankauthority.Record
    PredecessorGeneration uint64
    PredecessorLeadErases uint64
    Checkpoint ftlmetadatamixedcheckpoint.Checkpoint
}

func Read(layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ftlcheckpointbankreader.ReadPage) (Candidate, bool, error)
```

Read one selected bank with `ReadVersionedFrame` and use the mixed
codec's `DeclaredLength` callback. Return the zero candidate, false,
and the exact lower outcome on absence or refusal. On a bound frame,
decode its bytes once through the mixed codec. If decoding refuses,
return the zero candidate, false, and its exact error.

Compare the decoded mixed sequence with the bound authority's sequence.
A mismatch returns the zero candidate, false, and the existing
`ftlcheckpointbankreader.ErrMixedSequenceMismatch`. Otherwise return
the checked authority and its predecessor fields, the owned typed
checkpoint, true, and nil. No second-bank reads or media writes occur.

Accept both already-admitted physical authority formats. Preserve the
absence of predecessor evidence in a version-one authority. A later
recovery step decides whether the evidence qualifies a displaced bank.
The existing legacy reader and selection APIs retain their contracts.

## Evidence

Compose independent stored bytes from both checkpoint codecs, both
authority formats, and both bank orientations. Apply committed and
lost-response program cuts, and check exact page-read traces. Use
one- and multi-fragment frames, malformed CRC and physical envelopes,
and a valid authority with the wrong mixed sequence. Check empty and
missing banks, version-byte refusal, failure versus read precedence,
and retained decode ownership when the page callback reuses storage.
Include lowest and greatest admitted nonzero sequences. Keep named
mutation controls for omitting the rank comparison and selecting the
legacy codec for version two. Run both recipes, tidy, race, vet, 100,000
guided inputs, Linux/386 execution, and Windows AMD64 compilation.
