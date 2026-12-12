# DB05e3b3g2 — Decode the two committed NAND metadata record families

Use the [physical slot envelope](DB05e3b3g1-ftl-metadata-slot-envelope.md)
before dispatching a frame. The 53-byte page can hold a mapping record
or an [erase intent](DB05e3b3f-ftl-erase-intent-frame.md).

Add the pure Go package `ftl-metadata-record-slot` with one inspection
function.

```go
type Family uint8

const (
    NoRecord Family = iota
    Mapping
    EraseIntent
)

type Observation struct {
    State       ftlmappingrecordpage.SlotState
    Family      Family
    Mapping     ftlmappingrecord.Record
    EraseIntent ftleraseroleevidence.RetainedIntent
}

func Inspect(page nandpageprogramcuts.PageState) (Observation, error)
```

Forward envelope refusals with a zero observation. Erased and spent
pages report the envelope state and `NoRecord`, with zero record fields.
For a committed frame, dispatch `FTLM` to the mapping decoder and `FTLE`
to the erase-intent decoder. Expose the selected family and record only
after successful decoding. Unknown magic returns a typed family error.
An underlying decoder refusal keeps its exact error identity and returns
a zero observation. The exposed erase-intent mask owns its storage.

Exercise both real record families under every program cut and check the
52-byte valid-prefix boundary. Check exact decoder refusal classes,
unknown committed magic, damaged frame fields, irrelevant bytes in a
spent page, and zero fields for the inactive family. Compare the old
mapping reader and the mixed path for mapping records. Use an independent
model, normal native builds, bounded guided fuzz, race, vet, and a
clean-controlled mutant that dispatches before the terminal mark.

Use the same package-relative Go command list in `BUILD` and
`BUILD_windows`. Include normal coverage, race and vet. The repository
executor supplies the working directory and runs each command separately.

Fault-aware reads and stream ordering use this classifier in separate
slices.

## Local evidence

The independently written model matched 16,896 combinations of terminal
state, marker and record family, and 79 malformed widths. It also matched
168 concrete program cuts across publish, loss and erase-intent records
and checked that two returned erase masks own independent storage.

The exact emitted recipe passed in a fresh path with spaces with 100%
statement coverage, race and vet. The package campaign ran 100,000 guided
inputs and the dispatch-before-terminal mutant failed its intended test.
The graph grew from 5,993 to 5,994 packages and the recipe inventory from
5,992 to 5,993. All existing rows were identical. The package is a pure
Go leaf with no shared-fixture input.
