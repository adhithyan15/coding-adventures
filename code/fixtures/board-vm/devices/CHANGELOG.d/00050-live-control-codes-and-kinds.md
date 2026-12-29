### Changed

- The board code table gains BVM01's codes `0x0006` to `0x0008`, `0x0210` to
  `0x021A` and `0x0221`, each mapped to one kind: `Busy` is `busy`;
  `NoSession`, `StaleSession`, `NoUploadInProgress` and `ProgramNotLoaded`
  are `board_reset`; the chunk order, conflict and CRC errors are `link`;
  the errors the builder rules out are `internal`; the upload refusals a
  run causes are `busy`.
- BVM04h's new session kinds map to kinds here: `reset_detected` and
  `session_lost` to `board_reset`, `unresponsive` to `link`,
  `run_in_progress` to `busy`, `raw_authority` to `config`.
- The `any` answer class gains `BOOTLOADER_REBOOT`, `RUN_STATUS` and
  `PROGRAM_DROP`, the requests BVM01 now lists.
- The `StaleSession`, `session_lost` and `run_in_progress` mappings are
  decisions made in this change and await the owner's review.

### Security

- The refusal for raw authority covers a hex upload (`upload .. hex`,
  `upload_hex`) as well as `asm`: caller-supplied module bytes have
  whole-board authority however they are spelled.

### Tests

- A negative control for every new code, kind and request: dropping its
  row is reported by the protocol check, and giving a code another kind is
  reported by the comparison with BVM26's table.
