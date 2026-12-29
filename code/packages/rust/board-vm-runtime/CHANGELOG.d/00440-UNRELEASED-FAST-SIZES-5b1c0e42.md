## Unreleased: fast statics are const and bounded; per-port sizes

- `Workspace::new`, `FastForm::new` and `ImageSlot::new` are `const`, so a
  board builds its statics at compile time. `ImageInfo::EMPTY` and
  `HighWater::EMPTY` are added.
- A build with `fast-form` fails if the workspace passes 1,300 bytes or
  `FastForm` 352.
- A timed fast entry that found an owed sleep on a run not yet started (it
  cannot happen) now ends the slice and releases like any other failure.
- BVM27 1.4 records what the fast form costs each port.
