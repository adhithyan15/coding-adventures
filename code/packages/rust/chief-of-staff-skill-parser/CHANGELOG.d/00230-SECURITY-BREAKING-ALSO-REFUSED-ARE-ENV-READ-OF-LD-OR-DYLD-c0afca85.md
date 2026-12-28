- **Security, breaking:** also refused are `env:read` of `LD_*` or `DYLD_*`
  (`UnsupportedCapability`); any `env:read` beside a `proc:exec`, and a
  `proc:exec` path at or below an `fs:write` directory (new
  `ConflictingCapabilities` variant); `fs` targets at or below `/proc`, `/sys`
  `/dev` or `/.vol` (in any ASCII case, for `fs` and absolute `proc:exec`
  targets); default-ignorable (invisible) characters and line separators in
  `fs` and `proc` targets; and non-ASCII `proc:exec` targets.
