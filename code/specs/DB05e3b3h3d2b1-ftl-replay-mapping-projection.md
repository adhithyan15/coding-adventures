# DB05e3b3h3d2b1 — Replay mapping records at their original mixed-stream ranks

The [mixed cursor](DB05e3b3h1-ftl-mixed-record-sequence.md) admits
one global sequence for mapping and erase-intent records. The
[mapping-only owner cursor](DB05e3b1-ftl-replay-owner-state.md) expects
adjacent mapping ranks. Filtering the mixed stream can leave a
mapping publication at rank 1, an erase intent at rank 2 and the
next mapping publication at rank 3. Keep those original ranks when
rebuilding owners. A later publish or loss record can name rank 3
as its prior publication.

Extend Go `ftl-mapping-replay-owners` with one pure operation.

```go
func ReplayMappingProjection(
    logicalCount, physicalCount int64,
    records []ftlmappingrecord.Record,
) ([]Owner, error)
```

The recovery caller projects mapping records from an accepted,
duplicate-free mixed window, keeping their order. It keeps the
records stable during the operation. The mixed cursor establishes
global continuity and duplicate handling. This operation deals with
membership and order in the mapping projection.

Validate the geometry first with the existing constructor. Visit
records in supplied order. For each record, apply the existing mapping
record codec validation, then require its original sequence to be
strictly greater than that of the preceding mapping record. Use
`ErrProjectionOrder` for a repeated or descending sequence. A gap
is valid in the projection, including before the first mapping.
Apply the same address, prior-publication and physical-owner rules
as the existing mapping-only `Apply` operation. Preserve the first
record refusal and return nil on any refusal. A successful result
owns an ascending-logical snapshot. An empty projection returns
nil owners and a nil error.

Share the private semantic transition with the mapping-only operation
and keep its public API, cursor and first-error behavior unchanged.
The projection needs no mixed-record or media dependency. Its
caller pairs it with mixed-window admission and later terminal image
qualification.

Exercise standalone mapping replay alongside mixed histories and a
separate owner oracle. Cover gaps around reuse and loss, duplicates
or older input, conflicting owners, invalid codec fields, mixed
refusals and detached outcomes. Check a history with mapping ranks
1 and 3 around an erase intent and a loss referring to rank 3.
Run both build lists, coverage, race, vet, 100,000 guided inputs and
clean mutation controls for renumbering accepted publications and
allowing equal or descending ranks.

## Local verification

The implementation is in `3b9b174df56`. An independent fixed-array owner
oracle matched 137,561 histories, including 24 admissions, first
refusals, reuse, retained publication ranks and the maximum sequence.
The external caller passed race and vet.

Both command lists passed at 96.3% statement coverage with race and
vet. Module tidy and the 100,000-input guided campaign passed. All
seven clean mutation controls reached their intended assertions.
The 6,008 package records and 6,007 recipes remained byte-identical.
