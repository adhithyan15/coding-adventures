## [Unreleased] — Linux x86-64 full precise entry snapshots

- Capture all six incoming SysV nonvolatile integer words in the naked entry
  before compiled collector code can reuse stack scratch. Both full precise
  symbol families pass this snapshot to the root constructor.
- Exclude collector scratch only after validating the entry snapshot and stable
  mutator boundary; preserve caller-frame and registered-global roots, and refuse
  malformed bounds without collecting.
- Add native trampoline transport/preservation, isolated heap root-input, and
  direct full-entry liveness controls. The original 13-byte buffer assertion is
  unchanged. Other collection families/platforms and complete coverage/Miri
  qualification remain separate validation work.
