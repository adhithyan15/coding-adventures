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
