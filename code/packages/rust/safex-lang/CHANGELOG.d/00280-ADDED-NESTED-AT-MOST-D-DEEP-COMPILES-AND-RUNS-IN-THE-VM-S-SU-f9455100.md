### Added — `nested … at most D deep` compiles and runs, in the VM's subset

`nested OPEN and CLOSE, at most D deep, containing X` now lowers to the VM's
`Nested` node. OPEN and CLOSE are one character each; X is one character, one
character set or a plural of a named set. It runs in every scope and with every
operation.

- Longer delimiters and other content are still `SFX-NYI-001`, and the message
  says what is supported.
- Equal delimiters are `SFX-PRIM-004`, a depth of 0 is `SFX-BOUND-001`, a depth
  above the limit is `SFX-LIM-003`, and `nested` inside `after` or `before` is
  `SFX-IR-003`.
- A list whose item or separator holds `nested` is refused (`SFX-LIM-007`): the
  §7.5 list check does not read it.
