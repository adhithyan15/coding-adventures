## Unreleased — a response the board cannot fit is a board fault

- When the device cannot encode its answer to an intact request into its
  payload buffer (`ProtocolError::OutputTooSmall` from a response encoder),
  it now replies `BoardFault` (0x0400) with "response too large for the
  board". It replied `InvalidFrame`, "invalid frame", which sent the
  diagnosis of an Uno R4 WiFi that could not answer CAPS_QUERY to the serial
  wire. Only response encoders return OutputTooSmall here; request decoding
  fails with its own errors, which keep their codes.
- BVM01 states the rule, and that a CAPS_REPORT is one frame.
- Test: a descriptor of 16 long-named capabilities answers CAPS_QUERY with
  BoardFault and that message, then still answers PING. Negative control:
  the old mapping fails it.
