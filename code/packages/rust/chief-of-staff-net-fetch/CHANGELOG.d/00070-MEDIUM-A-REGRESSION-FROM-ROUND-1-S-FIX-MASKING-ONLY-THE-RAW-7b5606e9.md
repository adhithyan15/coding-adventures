- **MEDIUM**, a regression from round 1's fix: masking only the raw buffer
  missed an echo that chunked framing had split. The decoded body is now
  masked too.
