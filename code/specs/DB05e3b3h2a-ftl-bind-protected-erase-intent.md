# DB05e3b3h2a — Bind one selected protected erase intent

Use one [qualified protected record](DB05e3b3g3b-ftl-protected-mixed-record-reader.md),
the expected sequence supplied by recovery, and the terminal observation
for one target block. Apply the existing
[erase-role qualification](DB05e3b3d-ftl-interrupted-erase-role-evidence.md)
to that selected record. Ordering, selecting a pending intent from the
stream, and applying roles to the device are separate transitions.

In the pure Go `ftl-protected-erase-intent` package, define
`Bind(geometry ftleraseroleevidence.Geometry, sequence uint64,
record ftlmetadatarecordreader.Observation,
target ftleraseroleevidence.BlockObservation) (Binding, error)`.
`Binding` carries `MetadataBlock`, `MetadataPage`,
`MetadataCompletedErases`, `TargetBlock`, `TargetCompletedErases`,
`Sequence`, and `Roles []ftlpagemap.PhysicalStatus`. Coordinate fields
are `int64` and sequences and generations are `uint64`.

Require a committed erase-intent observation with a zero mapping field.
That shape check returns `ErrIntentRequired` before block qualification.
Forward `Qualify` errors with their exact identity and return a zero
binding on every refusal. Use the expected sequence supplied by the
caller and the target's observed block and generation for qualification.
Copy the qualified metadata position and metadata generation into the
result as provenance. A metadata slot and its named target describe
different locations, so their generations can differ.

A successful binding records the expected sequence, actual target
position and generation, and the qualifier's detached roles. The
caller keeps the supplied masks stable during the call. Check shape
and refusal precedence, stale or future generations, missing and wrong
sequences, already-completed and budget-exhausted blocks, inconsistent
physical markers, different metadata and target coordinates, and
ownership in both directions. Cover each reachable page-role outcome
with an independent model, race, vet, bounded guided fuzz and clean
mutation controls for substituting a record sequence or metadata generation.

The [raw restart contract](DB05e3b3c-ftl-restore-interrupted-erases.md)
allows more than one interrupted block. A later slice will match the
selected set to that terminal image. The [capture contract](DB05e3b3e-ftl-erase-intent-capture.md)
supplies a retained record before erasing a block. Stream selection will
need to define whether a later capture replaces a pending record for
the same generation and how to recognize an already completed erase.

## Local evidence

Commit `af7a910fe7e` matched 442,368 independent decisions and 64
admitted role bindings. Ownership checks held across caller and result
mutations. Native tests included 5,456 stale and marker combinations,
6,000 seeded inputs, 100,000 guided inputs and two named mutation
controls.

The emitted recipe passed in a fresh path with spaces at 100%
statement coverage, with race and vet. Linux/386 passed under QEMU
and a Windows/amd64 test binary compiled. The tidy module manifest
adds one graph row and one recipe to the prior exports.
