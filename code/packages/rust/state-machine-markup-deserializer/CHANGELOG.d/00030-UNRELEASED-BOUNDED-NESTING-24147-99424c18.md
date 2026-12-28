## Unreleased bounded nesting and linear statements (#24147)

### Security

- Inline tables are read to a depth of 64, the JSON reader's limit; deeper
  input is `NestingTooDeep`. It used to overflow the stack and abort the
  process.
- A value spread over many lines is scanned once. The whole statement was
  re-read after every line, which cost time in proportion to the square of the
  line count.
