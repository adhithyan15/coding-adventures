### Fixed

- The memo of dead states is used only for programs whose threads carry no
  history: an exhaustive match over the opcodes gates it, so a future
  `EqualText` cannot inherit an unsound memo. It is also skipped if a program
  counter would not fit 32 bits.
- The memo now charges its queue's capacity, not its length, and `commit`
  counts the pending marks still held, so its real heap stays within what it
  charged.
- Refusing a program whose workspace no call could hold is `SFX-LIM-006` (it
  was `SFX-LIM-004`), as SAFEX00 assigns it.
- Building keyword tries is charged to `max_compile_steps`.
