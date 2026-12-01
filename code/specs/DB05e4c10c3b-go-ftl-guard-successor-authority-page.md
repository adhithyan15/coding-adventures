# DB05e4c10c3b — Guard both NAND checkpoint authority versions

Store the successor authority in one NAND page with the same final
commit marker as version one. Decode the predecessor evidence only
after the physical envelope represents a complete program.
[Guarded authority](DB05e4c5-go-ftl-checkpoint-authority-page.md) ·
[Successor codec](DB05e4c10c3a-go-ftl-checkpoint-predecessor-authority.md)

Extend `ftl-checkpoint-authority-page`.

```go
type Binding struct {
    Authority             ftlcheckpointbankauthority.Record
    PredecessorGeneration uint64
    PredecessorLeadErases uint64
}

func EncodeSuccessorSlot(value ftlcheckpointbankauthority.Successor) ([SlotSize]byte, error)
func InspectVersioned(page nandpageprogramcuts.PageState) (Binding, ftlmappingrecordpage.SlotState, error)
```

Encode one version-two frame using the successor codec. The final byte
is the commit marker. Preserve the codec's first error and return a
zero slot on refusal. Keep the old encoding and inspection entry
points compatible with version one.

Use `InspectEnvelope` before reading a version. Erased and spent
pages return a zero binding and the exact envelope state. A physical
refusal returns zero binding and state. For committed bytes, choose
the explicit version-two codec when the version byte is 2 and reuse
the version-one decoder otherwise. This preserves magic and version
precedence for malformed committed pages. Preserve the exact codec
error with zero output. In a valid version-one binding both predecessor
fields are zero. Version two carries both checked fields, with a
nonzero predecessor generation. A later bank reader verifies the full
checkpoint before relying on that evidence.

Run both versions through physical NAND program cuts at every prefix
and compare exact envelope states and bytes. Exercise erased and spent
states with invalid payloads, lost acknowledgement after the commit
marker, unknown versions, wrong magic and CRC-valid bad predecessor
fields. Run both Go lists, race, vet, tidy, 386, guided cases and clean
controls for interpreting a spent successor or routing v2 to v1.
