# ftl-checkpoint-lead-erase-intent-record (Go)

This package encodes the durable identity and pre-erase roles of a displaced
checkpoint-bank lead in one canonical 52-byte `FTLR` frame. The record binds
a selected successor bank and generation to the physical lead block, prior
erase count, mixed sequence, and ordered stale-page mask. Encode and Decode operate on memory values. Later packages handle slot
publication, erase authorization, and cold recovery.

```go
record := ftlcheckpointleaderaseintentrecord.Record{
    Bank: 1, Block: 3, Sequence: 9, SuccessorGeneration: 2,
    PriorCompletedErases: 4, Stale: []bool{true, false, true},
}
frame, err := ftlcheckpointleaderaseintentrecord.Encode(record)
if err != nil {
    return err
}
restored, err := ftlcheckpointleaderaseintentrecord.Decode(frame[:])
```

`Stale` is page-ordered and owns the pre-erase roles: `true` means Stale,
`false` means Free. Its length supplies the width (1–128). A lead record
requires at least one stale page. The block ordinal is 0–127, mixed sequence
is nonzero, successor generation is at least two, and prior wear is limited to
the portable `2^53−1` range. Encode and Decode return zero values on refusal;
Decode owns its returned mask. CRC-32C/Castagnoli covers bytes 0–47, and an
outer metadata-slot commit marker is added by a later adapter.

Ordinary `FTLE` data-erase records remain a separate format and policy. Matching
this record against a selected authority, allocating it in the ordered metadata
stream, and resuming an erase are follow-on responsibilities.

Run the native recipe from this module directory:

```sh
sh BUILD
```
