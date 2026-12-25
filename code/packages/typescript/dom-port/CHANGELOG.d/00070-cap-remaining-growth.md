## Unreleased

- Security (CWE-770): `control.captures` and `control.errors` are capped at
  `maxLog`, with `droppedCaptures` and `droppedErrors`. New budget field
  `maxComponents` (default 1,024). `events.listen` and `components.define`
  apply `maxNameBytes` before looking at the name.
