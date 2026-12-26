- **Security, breaking:** the Deno projection no longer over-grants `proc`,
  `env`, `fs` or `ffi` (#23059). `SKILL.md` now refuses `proc:fork`,
  `proc:signal`, `env:write`, `fs:list`, `fs:create`, `fs:delete` and every
  `ffi` action with `UnsupportedCapability`, and refuses wildcard, relative or
  `..` targets, `/` and a bare `~` as `InvalidCapability`. An absolute home
  path such as `/home/alice` cannot be detected by the parser. A `~/` path
  stays in the manifest but reaches no flag, because Deno does not expand `~`.
- **Security, breaking:** also refused are `env:read` of `LD_*` or `DYLD_*`
  (`UnsupportedCapability`); any `env:read` beside a `proc:exec`, and a
  `proc:exec` path at or below an `fs:write` directory (new
  `ConflictingCapabilities` variant); `fs` targets at or below `/proc`, `/sys`
  or `/dev`; invisible format characters in `fs` and `proc` targets; and
  non-ASCII `proc:exec` targets.
