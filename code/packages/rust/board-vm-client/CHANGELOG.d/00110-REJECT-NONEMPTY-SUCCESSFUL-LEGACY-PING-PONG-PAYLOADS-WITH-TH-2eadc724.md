- Reject nonempty successful legacy `ping()` PONG payloads with the existing
  `ProtocolError::PayloadLengthMismatch`. Regression coverage exercises literal
  payload lengths 0, 1, 3, 4, and 5; refusal performs no retry and consumes no
  second response.

