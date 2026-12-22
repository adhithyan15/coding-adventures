- Validate the channel definition before importing the caller's CMK in
  `create_epoch_channel`. Custody slots are keyed by `(channel_id, epoch)` and
  the first writer wins permanently, so importing first let a caller presenting
  a mismatched definition claim an unclaimed slot and then fail -- leaving the
  legitimate import to hit `conflicting_active_key` forever. Fail-closed, but
  permanently wedged. D18T only requires custody before *state*.

Both defects were found by the security review of the Go port (#11894) and are
covered here by tests verified to fail when either fix is reverted.

## 0.1.0

