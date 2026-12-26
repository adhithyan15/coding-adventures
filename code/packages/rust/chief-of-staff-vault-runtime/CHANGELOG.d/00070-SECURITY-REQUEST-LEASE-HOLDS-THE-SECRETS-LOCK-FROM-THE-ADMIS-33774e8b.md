- **Security**: `request_lease` holds the secrets lock from the admission
  decision through to indexing the new lease. Releasing it earlier let a
  concurrent rotation drain the index in between, leaving a live capability over
  pre-rotation bytes that nothing could revoke. Pinned by a threaded test — the
  barrier-synchronised version of that test did *not* reproduce the race, so the
  test is a sustained hammer instead.
