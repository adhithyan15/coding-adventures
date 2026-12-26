## [Unreleased] — A newer ban beats an older invite (#22884)

### Security

- `MODE +b` drops the recorded invitations its new mask matches; a later
  operator invitation still lifts the ban.
- `INVITE` answers `403` for a channel name with a comma.
