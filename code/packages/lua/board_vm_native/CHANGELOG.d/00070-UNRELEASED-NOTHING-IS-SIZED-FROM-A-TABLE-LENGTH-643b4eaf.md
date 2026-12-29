## Unreleased: nothing is sized from a table length

### Security

- A sparse table argument no longer makes the module reserve memory for its
  border (which aborted the interpreter); its first hole is refused.
