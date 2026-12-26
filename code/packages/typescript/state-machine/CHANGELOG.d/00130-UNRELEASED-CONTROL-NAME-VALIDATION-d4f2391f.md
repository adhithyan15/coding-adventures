## Unreleased: control name validation

### Security

- `definitionFromStatesJson` refuses a machine, state, event, guard or effect
  name outside `[A-Za-z][A-Za-z0-9_-]{0,127}` with `INVALID_NAME`;
  `vectorsJson` and `toMermaid` check again, and `check` reports `bad-name`
  for all five kinds (#22776).
- `definitionFromStatesJson` has the size and count limits of the Rust readers,
  refuses duplicate keys, and no longer repeats raw input in messages.
- `check` and `vectorsJson` are bounded (65,536 pairs; findings `too-large`
  and `truncated`).
- The writers also check `initial`, transition and refusal references.
