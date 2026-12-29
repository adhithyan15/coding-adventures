## RECHECK SELECTED INSTALLED INPUTS AFTER INERT PROBE

- Re-read the same three selected inputs through the existing 4096-byte bounded
  reader after the inert runtime record passes its pin checks. Reject drift
  before creating the installed test case. Opaque temporary fixtures and an
  injected case factory cover the pre-case boundary without executing a
  selected interpreter or entering case setup. Full source, context, plan and
  pre-return cleanup binding remain open.
