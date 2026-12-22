# 0.9.1 - VER04y slice 8: no top-level spec declares `profile machine` (test only)

- `tests/profile_hardware.rs::no_top_level_spec_declares_the_hardware_profile` now also
  refuses a top-level `code/specs/*.warrant` whose header says `profile machine`, the other
  member of the hardware family, for the reason of VER04w 11 (two tests read every top-level
  document and must never be handed one). A second test pins that the header reader says yes to
  the shared machine fixture and no to an ordinary and a hardware header, so the scan can fail.
- No source change.
