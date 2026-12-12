# Changelog

## Unreleased

- Add `ProgramCheckpointSlot` to write one guarded 53-byte checkpoint payload.
- Publish one durable logical NAND write through a data-page program, mapping
  record append, and exact-media reopen.
- Reopen a settled page map with its matching raw capture, retain metadata and
  retirement fences, and resume only interrupted data-block erases.
- Prepare a detached settled page-map snapshot from captured mixed metadata,
  terminal owner checks, and bound interrupted erase roles.
- Read the append-only metadata window directly from a raw physical capture,
  sharing the installed reader's ordered scan and refusal precedence.
- Publish or reuse one current-generation erase intent through the installed
  append-only metadata window, including lost-ack recovery.
- Read the installed append-only metadata window in physical order, replay its
  committed mixed-record prefix, and retain the next erased slot.
- Read the complete append-only metadata reservation in physical order, admit
  its committed mixed-record prefix, and retain the first erased append slot.
- Add a data-erase entry point that checks selected installed authority against
  the fresh target capture before forwarding the raw erase cut.
- Add protected FTLE erase-intent slot programming with shared guard and read
  checks, all 56 media cuts, and mixed-reader readback.
- Add `ObserveMetadataRecord` for qualified FTLM/FTLE slot reads while retaining
  the observed physical generation separately from the record's target data.
- Fence direct data-block erases against metadata, factory-bad, draining, and
  retired blocks before forwarding to the raw NAND erase transition.
- Add `SelectDataVictim` to combine current roles, metadata and retirement
  fences, incomplete-erase quarantine, and erase-budget readiness. Return a
  read-only split-mask copy-aware victim result without changing raw lifecycle
  behavior.
- Protect a data evacuation across begin, each re-planned copy, and finish by
  recomposing the current metadata and retirement policy at every command.

## Unreleased

- Add a metadata-aware host-write and retirement-copy adapter that preserves
  reserved metadata blocks across allocation and copy cuts.
- Add protected metadata slot observation. Check the fault-profile geometry,
  selected reservation and earliest live data owner, then forward detached raw
  block evidence to the admitted slot reader without mutating device state.
- Add protected metadata slot programming. Share the same qualification gate,
  check current readability before encoding, and forward the exact `EncodeSlot`
  payload and cut to the unowned physical-page transition.
