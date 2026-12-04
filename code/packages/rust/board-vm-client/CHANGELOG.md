# Changelog

## Unreleased

- Bound RUN return-value reservation by the encoded report and validate
  transport response lengths, response markers, ERROR message types, and inner
  request ids.
- Added bounded payload-count boundary cases and a 4,096-case response-envelope
  matrix covering all 256 flag bytes, core and opaque message types, and
  outer/inner request-id relations. The matrix records that this client accepts
  `FLAG_RESPONSE_REQUIRED` on replies while cross-implementation behavior
  remains unspecified by v1.
- Validate high-level HELLO_ACK selections against the offered v1 version and
  require the returned host nonce to match the outstanding HELLO request.
- Added the public `ClientError::HelloNonceMismatch` variant for a HELLO_ACK
  that echoes a different host nonce. This is a source-breaking API addition
  for downstream exhaustive matches on `ClientError`.
