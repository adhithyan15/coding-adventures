# DB05e3b3h2b2 — Bind the selected erase intents to the terminal image

Match one supplied selection to every incomplete block in an
[ordered physical capture](DB05e3b2a-ftl-physical-media-capture.md).
Recovery already selected each committed record and its expected
sequence. Use [shared geometry admission](DB05e3b3h2b1-ftl-erase-role-geometry-admission.md)
and [single-block binding](DB05e3b3h2a-ftl-bind-protected-erase-intent.md)
to qualify the set.

In the pure Go package `ftl-erase-intent-set`, expose:

```go
type Selection struct {
    Block    int64
    Sequence uint64
    Record   ftlmetadatarecordreader.Observation
}

func BindSelectedSet(geometry ftleraseroleevidence.Geometry,
    blocks []nandblockerasecuts.Block, selections []Selection) (
    []ftlprotectederaseintent.Binding, error)
```

Check geometry first. Require exactly the observed block count, with
block ordinal given by each position in `blocks`. In ascending block
order, require the configured page width in every block and a completed
erase count within the configured ceiling. At this boundary, block
width is the count of pages and the only page field qualification
needs is the programmed marker. Preserve the geometry and erase-count
errors and give block-count and page-count mismatches typed errors.

Index the caller's selections in their supplied order by `Selection.Block`.
Refuse an out-of-range block, a selection for a completed block, or a
duplicate selection, in that order for each entry. After indexing,
identify a missing selection in ascending incomplete-block order.
Then bind each selected block in ascending ordinal order. Use the
caller-supplied sequence and the target's exact observed generation.
The single-block binder checks that the decoded intent actually names
that target. Forward its first error unchanged.

Return nil bindings on any refusal. A terminal image with no incomplete
blocks and no selections returns an empty result. A successful result
owns the role slices, is ordered by target block, and preserves the
metadata provenance. The caller keeps supplied values stable during
the call. Bound scratch storage by the admitted geometry. Selection
from the full stream and device restoration are separate transitions.

Use an independent finite model for geometry, image shape, selections,
validation order, missing or extra targets, two interrupted blocks,
and a late refusal after a valid first binding. Check input and result
ownership and compare single-target outcomes to the admitted binder.
Use the emitted recipe, race, vet, bounded guided fuzz and clean
mutation controls for accepting a missing target and returning partial
bindings after refusal.

## Local evidence

Commit `949fd951271` matched 138,875 independent three-block decisions
and 72 multi-block bindings, including reversed selection order and
detached results. The package suite compared 279,552 two-block
decisions and 6,000 seeded histories, and passed 100,000 coverage-guided
inputs and both mutation controls. The emitted recipe passed at 100%
statement coverage with race and vet. Linux 386 passed under QEMU;
the Windows amd64 test binary compiled. The repository exports added
only this package and its recipe, giving 5,999 graph rows and 5,998
recipe rows.
