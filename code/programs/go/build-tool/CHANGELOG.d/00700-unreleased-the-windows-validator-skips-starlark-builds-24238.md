### Fixed

- **BUILD validation no longer reads a Starlark file as shell lines** (#24238).
  A `"""` docstring in a Starlark `BUILD_windows` was rejected as an unclosed
  `"`. The Windows line, Windows `VAR=value`, Lua, Perl and Haskell rules now
  classify each file they read and skip Starlark ones. A Starlark file is still
  checked by the evaluator on the platform that selects it.
- The same rules now check a shell `BUILD_windows` (or other platform file)
  even when the package's host BUILD is Starlark.
- A top-level `_targets.append(...)` identifies a BUILD file as Starlark.
- The Windows line rules classify a `BUILD_windows` on the bytes as read, as a
  run does. A file starting with two byte order marks was skipped as Starlark
  but run as shell.
