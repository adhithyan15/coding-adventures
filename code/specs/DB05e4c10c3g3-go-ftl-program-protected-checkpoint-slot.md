# DB05e4c10c3g3 — Program one planned checkpoint slot on protected NAND

Bind a prepared checkpoint payload to the real physical metadata
program boundary. Reuse the same reserved-block and owner checks as
the existing protected mapping-record writer.
[Guarded bank program](DB05e4c10c3f2-go-ftl-program-successor-checkpoint.md) ·
[Captured mount](DB05e4c10c3g1-go-ftl-mount-captured-checkpoint.md)

Extend `ftl-metadata-device` with `ProgramCheckpointSlot`. Accept the
same device, metadata layout, retirement ledger, fault profile, physical
block and page, and cut as `ProgramMetadataSlot`. In place of its mapping
record, accept the exact `[53]byte` payload planned for the checkpoint.
Return the same device value, lower program receipt and error types.

Reuse `qualifyMetadataSlot`, then the selected slot's protected read
check. Require a programmed-envelope payload with the committed terminal
byte before attempting physical work. Preserve invalid-marker errors,
and use a stable typed refusal for a spent payload. The higher layer
supplies the ordered encoded fragments and authority. The payload may
be a continuation fragment, so per-slot admission checks the envelope.

Invoke `ProgramUnownedPage` with the original payload and cut. Return
the exact lower outcome. Preflight refusals return the original device
and zero receipt. A valid cut can return changed physical bytes and an
unacknowledged receipt. The following bank operation carries that device
value forward and remounts after an uncertain result.

Cross data and reserved addresses, live data owners on any reserved
block, unreadable blocks, geometry and coordinate precedence, invalid
or spent payloads and every NAND program prefix. Compare complete
observed media, unchanged neighbors and exact lower receipts. Run both
lists, race, vet, tidy, 386, guided inputs and controls for bypassing the
owner fence or ignoring a protected read error.
