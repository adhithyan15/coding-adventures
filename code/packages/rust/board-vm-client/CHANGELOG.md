# Changelog

## Unreleased

- Bound RUN return-value reservation by the encoded report and validate
  transport response lengths, response markers, ERROR message types, and inner
  request ids.
- Added bounded payload-count boundary cases and a 4,096-case response-envelope
  matrix covering all 256 flag bytes, core and opaque message types, and
  outer/inner request-id relations. The matrix exercises the shared production
  response-envelope validator directly; it is not 4,096 public end-to-end
  sessions. High-level session responses now require flags exactly `0x02` for
  success and `0x06` for ERROR, with matching outer and inner request ids.
  Generic codecs remain structural and unchanged.
- Validate high-level HELLO_ACK selections against the offered v1 version and
  require the returned host nonce to match the outstanding HELLO request.
- Added the public `ClientError::HelloNonceMismatch` and
  `ClientError::ResponseFlagsMismatch` variants. These affect exhaustive
  downstream matches on `ClientError`.
