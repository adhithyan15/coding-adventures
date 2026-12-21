- Validate the channel definition before importing the caller's CMK in
  `createEpochChannel`. Custody slots are keyed by `(channelId, epoch)` and the
  first writer wins permanently, so importing first let a caller presenting a
  mismatched definition claim an unclaimed slot and then fail -- leaving the
  legitimate import to hit `conflicting_active_key` forever. Fail closed, but
  permanently unrecoverable. D18T only requires custody before *state*, and the
  D18S write still follows the import. A `try`/`finally` with a `consumed` flag
  keeps the CMK erased exactly once on every path.

  Found by the security review of the Go port (#11894) and fixed there and in
  Python (#11898), Ruby (#11928), and Elixir (#11935); TypeScript was the last
  carrier.

## [0.1.0] - 2026-08-14

### Added

