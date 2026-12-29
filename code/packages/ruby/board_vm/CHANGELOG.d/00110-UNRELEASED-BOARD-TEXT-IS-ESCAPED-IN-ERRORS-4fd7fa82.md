## Unreleased: board text is escaped in errors

### Security

- `BoardError` escapes control and bidirectional characters in the board's
  message, and caps its length, so a board cannot write to the terminal or
  forge log lines through an exception. `decoded_response` is as sent.
