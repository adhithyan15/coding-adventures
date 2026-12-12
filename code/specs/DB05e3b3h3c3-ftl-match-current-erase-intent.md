# DB05e3b3h3c3 — Match a durable erase intent to current roles

Compare one [installed metadata observation](DB05e3b3g3c-ftl-observe-installed-mixed-record.md)
with a [successful capture](DB05e3b3e-ftl-erase-intent-capture.md) of
the current pre-erase roles. An intervening program can change a stale
mask while the completed-erase generation stays the same.
[Two-record witness](DB05e3b3h3a-ftl-erase-intent-ambiguity.md)

Add the pure comparison to the existing Go
`ftl-protected-erase-intent` package.

```go
func CheckCapturedIntent(
    record ftlmetadatarecordreader.Observation,
    capture ftleraseroleevidence.RetainedIntent,
) error
```

The caller supplies the installed record and the successful capture for
its intended sequence. Reuse the package's committed erase-intent
shape check and `ErrIntentRequired`. Compare the record's sequence,
target block and target completed-erase generation in that order.
Use the corresponding role-evidence mismatch errors. Then compare
the mask lengths and the ordered bits. Return
`ftleraseroleevidence.ErrInvalidEvidenceShape` for unequal lengths
and `ErrStaleMaskMismatch` for unequal bits. A matching intent returns
nil. Both inputs are read during the call and remain caller-owned.

The metadata observation's block, page and completed-erase count carry
its physical provenance. The comparison uses the target fields of the
decoded intent. Later controller composition establishes a unique
durable authority and uses the same device value to read the record,
capture the roles and start the erase.

Use an independent model over record shapes, signed block fields,
portable sequence and generation bounds and every small stale mask.
Cross multiple disagreements to pin precedence. Recreate the intervening
program witness with an actual capture and a committed installed record.
Verify unchanged input arrays and retained prior captures. Run both
recipes, race, vet, bounded guided inputs and clean mutation controls
for ignoring the target generation and accepting a differing stale mask.

## Local verification

The implementation is in `4d7bb2965fd`. An independent caller matched
327,680 comparison decisions across observation shapes, signed fields
and every mask through three pages. On 900 physical histories, it
programmed and reread an installed record, captured the target after
an intervening all-ones program, and observed the stale-mask refusal
at the unchanged target generation. The old capture still matched
the retained record. The caller checked physical metadata generation
separately, preserved prior device values and passed with race and vet.

The emitted recipe passed at 100% statement coverage with race and
vet. The package ran 21,590 exhaustive mask comparisons, 5,000
seeded histories, 100,000 guided cases and four mutation controls.
Both command lists ran on Linux. Linux/386 executed under QEMU
and the Windows/amd64 test binary compiled. The test dependency
moved from indirect to direct, and `go mod tidy -diff` passed.
All 6,002 graph rows and 6,001 emitted Linux recipes were byte-identical
to the previous export.
