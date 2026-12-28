## [Unreleased] — Security hardening of the IRC engine (#22884)

### Security

- Client messages containing CR, LF or NUL are refused before any state changes
  (a lone CR used to be relayed to other clients).
- Usernames, real names, channel names, topics, away text and reasons are
  bounded; relayed lines that would exceed 512 bytes get `417` instead.
- Error numerics echo `*` for a value that cannot be quoted.
- New `validate_settings`, `ConfigError` and the `MAX_*` limits.

### Fixed

- Long `353` and `319` replies are split over several lines.
- A leading `:` in a topic or away message is no longer stripped.
- IPv6 addresses starting with `:` are written as `0::1`.
- Channel modes are limited to ASCII letters.
