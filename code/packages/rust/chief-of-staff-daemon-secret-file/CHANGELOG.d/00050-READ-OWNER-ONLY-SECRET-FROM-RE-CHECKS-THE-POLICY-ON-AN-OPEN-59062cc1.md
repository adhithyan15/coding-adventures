- `read_owner_only_secret_from`: re-checks the policy on an open descriptor,
  then reads it with `pread` from offset 0, which neither depends on nor
  moves the offset it shares with the opener.

## [0.1.0] - 2026-08-09

### Added

