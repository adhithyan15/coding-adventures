# DB05e3b3h3b — Select one erase intent for an incomplete block

A prefix erase can leave two durable records that describe different
pre-erase roles for the same block and generation. Carry a record to
the role binder only when that exact identity has one candidate.
[Ambiguity audit](DB05e3b3h3a-ftl-erase-intent-ambiguity.md)

Expose the following pure Go operation in `ftl-erase-intent-selector`.

```go
func SelectUnique(
    targetBlock int64,
    targetCompletedErases uint64,
    accepted []ftlmetadatarecordreader.Observation,
) (ftleraseintentset.Selection, error)
```

The target pair comes from the incomplete block in the terminal capture.
The supplied record slice contains the whole sequence-admitted window
available to recovery. Each observation comes from a qualified protected
read whose slot advanced the [mixed sequence cursor](DB05e3b3h1-ftl-mixed-record-sequence.md)
with an `Accepted` outcome. The caller keeps observed coordinates and
generation on that observation and excludes `Duplicate` outcomes. The
caller keeps the input and nested masks stable for the call. Stream
admission and assembly of this window are their own transitions.

Refuse a negative block or a generation above the erase-intent codec's
portable ceiling with `ErrInvalidTarget` before scanning the window.
In that window, consider the erase-intent record's target block and
completed-erase count, distinct from the metadata page coordinates.
Mapping entries and entries for other blocks or generations contribute
zero matches. Return `ErrMissingIntent` for zero exact matches and
`ErrAmbiguousIntent` for two or more. Two distinct accepted frames with
the same stale mask still count as two candidates.

Return the zero selection on each refusal. For one match, preserve the
entire observation and sequence in the existing
[selection type](DB05e3b3h2b2-ftl-bind-selected-erase-intent-set.md).
Copy its stale mask before returning. A successful result owns a mask
of at most 128 positions. Scan at most the supplied window and allocate
only the successful result's copy.

The selected-set binder checks the target geometry, erase state, mask
width and page markers. Recovery composition still needs to establish
that it holds a complete retained window for the captured media,
including whether a newer generation record signals an inconsistent
capture. A durable producer fence and any supersession rule also have
their own contract.

Compare with an independent finite model over several target blocks and
generations, mixing mapping, stale, exact and future records. Include
two exact sequences carrying the same mask, records with earlier and
later metadata page coordinates, zero records, signed and portable
generation bounds, no input mutation and detached output. Replay the
two-record physical witness through the protected reader, sequence
admission and selector. Verify that missing and ambiguous outputs carry
no selection. Run the emitted recipe, race, vet, bounded guided fuzz and
mutation controls for ignoring the target generation and accepting
the later exact match after ambiguity.

## Local evidence

Commit `30d9292cbcf` matched 224,694 independent selector decisions
over 37,449 short H1-admitted windows. The check found 82,625 unique,
107,371 missing and 34,698 ambiguous results. It checked portable target
bounds, physical provenance and mask ownership across retained results.
The package replayed the two-record physical witness from actual
capture through protected read, H1 admission and selection. Each
single-record window selected and bound independently.

The emitted recipe reached 100% statement coverage with race and vet.
The package suite checked 864 finite windows, passed 100,000
coverage-guided inputs and detected both controlled mutations.
Linux/386 passed under QEMU, and the Windows/amd64 test binary compiled.
The exports gained this selector alone, giving 6,001 graph rows
and 6,000 Linux recipe rows.
