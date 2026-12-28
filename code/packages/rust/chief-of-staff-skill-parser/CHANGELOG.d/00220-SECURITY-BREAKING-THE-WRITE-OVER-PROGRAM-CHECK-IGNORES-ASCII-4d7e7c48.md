- **Security, breaking:** the write-over-program check ignores ASCII case, and
  beside an absolute `proc:exec` a non-ASCII `fs:write` path is refused. A
  `*_PROXY` `env:read` beside a `net:connect` is refused.
