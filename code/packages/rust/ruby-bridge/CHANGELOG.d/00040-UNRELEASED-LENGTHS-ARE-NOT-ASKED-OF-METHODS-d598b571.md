## Unreleased: lengths are not asked of methods

### Security

- `bytes_from_rb` no longer takes a String's length from `bytesize`: an
  override returning more read past the buffer.
- `array_len` no longer takes an Array's length from `length`, and answers 0
  for what is not an Array.
