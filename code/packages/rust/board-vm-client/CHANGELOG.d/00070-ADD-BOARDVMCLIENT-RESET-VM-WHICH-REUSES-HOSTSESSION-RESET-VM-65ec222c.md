- Add `BoardVmClient::reset_vm`, which reuses `HostSession::reset_vm_frame`
  and the checked response exchange. The method accepts only an empty,
  response-marked `RESET_VM` with the matching request ID; correlated board
  cleanup errors remain `ClientError::Board`, and nonempty successful payloads
  return the existing `ProtocolError::PayloadLengthMismatch` refusal.
