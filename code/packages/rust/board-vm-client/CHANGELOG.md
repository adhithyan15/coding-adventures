# Changelog

## Unreleased

- Add `BoardVmClient::reset_vm`, which reuses `HostSession::reset_vm_frame`
  and the checked response exchange. The method accepts only an empty,
  response-marked `RESET_VM` with the matching request ID; correlated board
  cleanup errors remain `ClientError::Board`, and nonempty successful payloads
  return the existing `ProtocolError::PayloadLengthMismatch` refusal.
- Test the operation against an independent raw-frame oracle, typed envelope
  refusals and same-client retries, plus the real `BoardVmDevice` and runtime
  cleanup path with a synthetic HAL that fails one close before retrying.
- Bound RUN return-value reservation by the encoded report and validate
  transport response lengths, response markers, ERROR message types, and inner
  request ids.
- Added bounded payload-count boundary cases and a 4,096-case response-envelope
  matrix covering all 256 flag bytes, core and opaque message types, and
  outer/inner request-id relations. The matrix records that this client accepts
  `FLAG_RESPONSE_REQUIRED` on replies while cross-implementation behavior
  remains unspecified by v1.
