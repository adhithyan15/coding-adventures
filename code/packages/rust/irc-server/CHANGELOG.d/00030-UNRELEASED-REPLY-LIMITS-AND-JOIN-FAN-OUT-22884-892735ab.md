## [Unreleased] — Reply limits and JOIN fan-out (#22884)

### Security

- `MAX_REALNAME_BYTES` is 128 (was 200 earlier in this change), so a `352` with
  every value at its limit fits 512 bytes. A connecting host over
  `MAX_HOST_BYTES` (63), or not a valid middle param, is recorded as `unknown`.
- `KICK` names the victim as registered, not as typed.
- `JOIN` skips empty names and acts on the first `MAX_JOIN_TARGETS` (10),
  answering `407` once for the rest (CWE-400).
- A test pins what `INVITE` of a registered nick sends today.
