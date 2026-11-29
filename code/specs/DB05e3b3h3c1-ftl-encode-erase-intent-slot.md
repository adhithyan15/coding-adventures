# DB05e3b3h3c1 — Encode one committed NAND erase-intent slot

Prepare the payload for writing the pre-erase role record in a
protected metadata page. Carry the fixed [FTLE frame](DB05e3b3f-ftl-erase-intent-frame.md)
and the terminal byte used by the [mixed slot reader](DB05e3b3g2-ftl-mixed-metadata-record-slot.md).

Expose `EncodeEraseIntentSlot(intent ftleraseroleevidence.RetainedIntent)`
in the existing Go `ftl-metadata-record-slot` package. Return a
`[ftleraseintentrecord.FrameSize + 1]byte` and an error. Forward the
exact codec refusal with a zero payload. For success, copy the complete
52-byte canonical frame and store the zero commit marker at byte 52.
The returned value owns its bytes independently of the stale mask.

The existing [page-program transition](DB04b1-nand-page-program-cuts-go.md)
determines when the payload becomes durable. From an erased page,
`BeforeAccept` leaves an erased slot. Every prefix cut at length 0
through 52 consumes the program opportunity but leaves the terminal
byte erased, giving a spent slot. At length 52 the entire frame is
present. `AfterMedia` and `Complete` write the full payload and decode
the erase intent. Only `Complete` acknowledges the write. The protected
program operation composes the slot qualification and raw program
transition in the next slice.

Use independent byte and commit-marker models, both portable frame
vectors, all mask widths 1 through 128, aligned and partial mask bytes,
signed and generation bounds, and paired invalid fields to preserve
codec refusal order. Run all 56 program cuts through the emitted
payload and existing mixed classifier. Retain the mapping envelope
tests. Verify input and output ownership, the emitted recipe, race,
vet and bounded guided fuzz. Test negative controls that leave the
terminal byte erased or discard a frame byte.

## Local evidence

Commit `b7e8f1980ec` matched 4,096 frames from an independent bitwise
CRC-32C model, 229,376 cut and decoder decisions, and 336 ranked field
decisions. Prefix 52 consumed the slot without exposing the complete
frame as committed. The package passed 100,000 coverage-guided inputs,
all three mutation controls, 100% statement coverage, race and vet.
Linux/386 passed under QEMU, and the Windows/amd64 test binary compiled.

All five caller modules passed their tests and vet. The 6,001 graph
rows and 6,000 Linux recipes matched the earlier exports. The candidate
and baseline tidy checks reported the same indirect-require grouping
diff.
