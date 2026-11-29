# DB05e4c10c3c — Read a complete versioned NAND checkpoint bank

Expose predecessor evidence only after the whole successor checkpoint
passes its physical and logical checks. Preserve the established read
order, typed refusals and version-one API.
[Bank reader](DB05e4c6-go-ftl-read-checkpoint-bank.md) ·
[Guarded versions](DB05e4c10c3b-go-ftl-guard-successor-authority-page.md)

Extend `ftl-checkpoint-bank-reader`.

```go
type VersionedCandidate struct {
    Candidate
    PredecessorGeneration uint64
    PredecessorLeadErases uint64
}

func ReadVersioned(area layout.Layout, bank layout.Bank, read ReadPage) (VersionedCandidate, bool, error)
```

Use the existing bank read sequence from the minimum reservation,
first committed fragment and declared length through the authority
and remaining fragments. At the authority page call `InspectVersioned`.
Share the bank, length, checkpoint trailer and mixed watermark checks
with the existing reader. An erased or spent first fragment or authority
means absent. Preserve the first error and return a zero candidate for
every refusal. The existing `Read` keeps its version-one authority
decoder and error ordering. The new candidate embeds the same detached
authority and checkpoint. Both predecessor fields are zero for v1.

Check physical traces for both bank orientations and both versions,
using actual NAND transitions including lost acknowledgements. Verify
wrong bank, wrong length, wrong trailer, wrong mixed sequence, malformed
wire, every read fault, erased or spent authority and borrowed callback
buffers. A later step makes the two-bank selection decision using raw
erase evidence. Run both lists, race, vet, tidy, Linux/386, guided tests
and controls for returning unqualified predecessor evidence or ignoring
an invalid version-two authority.
