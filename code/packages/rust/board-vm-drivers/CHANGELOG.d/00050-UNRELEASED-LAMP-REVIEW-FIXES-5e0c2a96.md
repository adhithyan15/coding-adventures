### Fixed

- A lamp no longer says `not_driven` because a run was answered with an
  error: the board may have refused before touching anything. It sends
  `RESET_VM` and says so only if that succeeds.
- Every `led` operation on another board's session is `config` and changes
  nothing; a lamp can end only its own reservation.
- A failed `close` sends `RESET_VM` while the session can still speak.

### Added

- `Session::release_all`: `RESET_VM`, no reservation, every lamp `unknown`.
