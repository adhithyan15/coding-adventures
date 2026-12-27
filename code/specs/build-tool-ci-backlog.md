# Build-tool CI backlog

- [ ] Add selective native CI checks for the remaining supported build-tool
  ports (C#, F#, Elixir, Haskell, Lua, Perl, Python, Ruby, Rust, Swift, and
  TypeScript) when each lane has a stable CI toolchain and test command. Each
  port should get its own `ci-gates.json` selector, run on its source plus the
  shared build-tool fixture/spec changes, and verify its selected/skipped
  outcome. Keep the Go implementation as the required repository builder.
