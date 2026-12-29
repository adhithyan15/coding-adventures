## Unreleased: an echo is not a reply

### Security

- A frame not marked as a response raises `ProtocolError`. A looped-back line
  echoed the request, which carries the reply's message type for a program
  upload and `store_program`, so both succeeded with no board.
