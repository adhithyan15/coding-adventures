- **Windows key adoption** (D18S P2.8b-1). The broker no longer refuses to
  run on Windows (exit 69): it adopts exactly the handles named in
  `CHIEF_OF_STAFF_HANDLES`, one per slot in slot order, refusing (66) a
  count, repeat or value that is not exact before any key is read, then
  reads each through `read_owner_only_secret_from`. New native test
  (`tests/broker_windows.rs`, windows-2025): the real broker binary,
  confined by the applier in its own container, comes up from key handles,
  and refuses a missing handle (66) or a short key (67).
