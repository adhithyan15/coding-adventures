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
  `/dev` or `/.vol` (in any ASCII case, for `fs` and absolute `proc:exec`
  targets); default-ignorable (invisible) characters and line separators in
  `fs` and `proc` targets; and non-ASCII `proc:exec` targets.
- **Security, breaking:** the write-over-program check ignores ASCII case, and
  beside an absolute `proc:exec` a non-ASCII `fs:write` path is refused. A
  `*_PROXY` `env:read` beside a `net:connect` is refused.
- **Security, breaking:** the title (new `InvalidTitle` variant), description
  and justifications may not hold control, bidi, zero-width-space or tag
  characters, and a justification needs 10 visible characters.
  `SkillParseError` is now `#[non_exhaustive]`.
- **Security, breaking:** macOS's `/.nofollow` and `/.resolve` prefixes are
  refused like `/.vol`, and bidi marks (U+200E, U+200F, U+061C) are refused in
  titles, descriptions and justifications.
