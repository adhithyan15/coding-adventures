# DB05e3b3g3b — Decode a mixed record from one protected metadata page

Connect the [protected raw read](DB05e3b3g3a-ftl-protected-raw-slot.md)
and the [mixed record classifier](DB05e3b3g2-ftl-mixed-metadata-record-slot.md)
in the pure Go package `ftl-metadata-record-reader`.

```go
type Observation struct {
    Block           int64
    Page            int64
    CompletedErases uint64
    Slot            ftlmetadatarecordslot.Observation
}

func ObserveSlot(block nandblockerasecuts.Block,
    profile nandinservicereadfaults.Profile, blockIndex, pageIndex int64) (Observation, error)
```

Qualify the selected page with the raw reader before any record
interpretation. Pass its detached bytes and physical programmed flag to
the mixed classifier. Preserve the first error's identity and return the
zero observation on either refusal. Successful erased and spent reads
carry the physical coordinates, completed-erase count and corresponding
slot state. A committed read also carries the decoded family and detached
record fields. The caller keeps the input block stable during each call.

`Observation.CompletedErases` describes the metadata block that held the
record. The generation fields inside a publish, loss, or erase-intent
record describe the locations named by that record and may differ from
the observed generation. Preserve both. Stream recovery will establish
record order and bind each record to its target in a separate slice.

Compare the composed reader with the physical and frame contracts over
both record families and all page-program cuts. Cross real refusals
including bad coordinates, unavailable blocks, incomplete erases, width
errors and malformed committed frames. Exercise physical generations
different from the encoded generation, exact error identity and all zero
fields on failure, and independent ownership of erase masks. Test
unselected malformed siblings. Use native coverage, race, vet, bounded
guided fuzz and clean-controlled mutants for skipping the protected read
or returning the record's generation as the observed generation.

## Local evidence

Commit `866780f64f1` matched 34,560 independent decisions across the
physical and frame refusal order. It admitted 96 readable combinations
and verified ownership of 24 returned erase masks. The package tests
crossed every page-program cut for each family and verified that
observed generations can differ from the encoded targets.

The emitted Linux recipe passed with 100% coverage, race and vet in a
fresh path with spaces. The guided campaign passed 100,000 inputs.
Both named mutants failed with the intended witness. Linux/386 passed
under QEMU, and a Windows/amd64 test binary compiled. The graph grew
from 5,995 to 5,996 packages and the recipe inventory from 5,994 to
5,995, retaining all prior rows.
