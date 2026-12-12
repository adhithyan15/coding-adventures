# DB05e3b3h3d1 — Bind interrupted blocks from the retained metadata window

Use the [installed append-only window](DB05e3b3h3c5a-ftl-read-append-only-metadata-window.md)
and a terminal physical image from the same captured device. Each
incomplete block needs one durable record for its current generation.
The bindings recover the page roles that a prefix erase can obscure.

Add the pure operation to Go `ftl-erase-intent-selector`.

```go
func BindWindow(
    geometry ftleraseroleevidence.Geometry,
    blocks []nandblockerasecuts.Block,
    accepted []ftlmetadatarecordreader.Observation,
) ([]ftlprotectederaseintent.Binding, error)
```

Use the accepted, duplicate-free observations from the complete
window. The caller keeps the block image, observations and nested
arrays stable during the operation. All refusals return a nil result.

1. Validate the role-evidence geometry, then require exactly its block
   count. Preserve the role geometry error and the selected-set
   binder's `ErrBlockCountMismatch`.
2. Inspect the erase-intent observations in accepted order. Check that
   each target lies within the image before indexing it. Use
   `ErrInvalidTarget` for an out-of-range target and
   `ErrFutureIntentGeneration` for a target generation greater than
   the current generation in that block. Mapping records contribute
   no erase authority. An older generation is historical.
3. For each incomplete block in ascending physical order, call
   [unique selection](DB05e3b3h3b-ftl-select-unique-erase-intent.md)
   with the block's current generation. Preserve missing and ambiguous
   refusals in that order of blocks. Complete blocks contribute no
   selection.
4. Pass the entire selected set and physical image to the
   [role binder](DB05e3b3h2b2-ftl-bind-selected-erase-intent-set.md).
   Preserve its image-shape, erase-count, prefix and role decisions.
   Bindings are returned in physical block order with detached roles
   and their original metadata provenance.

Compare against a finite independent model over complete and
incomplete blocks, missing and exact candidates, earlier and future
generations, mixed mapping records and ambiguous candidates. Check
two incomplete blocks whose accepted records appear in the opposite
order. Cross multiple faults to fix the first refusal. Add a downstream
witness with actual committed and interrupted device values, including
the same-generation ambiguity case and a completed older erase.
Run both command lists, coverage, race, vet, guided inputs and clean
mutation controls for skipping the future-generation check or using
an older candidate.

A following transition will restore the device with the whole role
set and resume eligible erases from their actual cut state.

## Local verification

The implementation is in `d12b31b76fa`. An independent public caller
replayed 3,528 real two-target interrupted histories. It compared
physical ordering, metadata and target generations, exact page roles,
and detached masks. It also passed race and vet. The owner and Luna
checked the same runtime bytes.

Both package command lists passed on Linux, with 100% statement
coverage, race and vet. Module tidy passed. The 100,000-input guided
campaign and all four clean mutation controls passed, including the
future-generation and older-candidate controls. The exported build
graph and Linux steps stayed byte-identical at 6,006 packages and
6,005 recipes.
