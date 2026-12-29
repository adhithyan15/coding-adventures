### Fixed

- **BUILD validation no longer reads a Starlark file as shell lines** (#24238).
  A `"""` docstring in a Starlark `BUILD_windows` was rejected as an unclosed
  `"`. The Windows line, Windows `VAR=value`, Lua, Perl and Haskell rules now
  classify each file they read and skip Starlark ones. A Starlark file is still
  checked by the evaluator on the platform that selects it.
- The same rules now check a shell `BUILD_windows` (or other platform file)
  even when the package's host BUILD is Starlark.
- A top-level `_targets.append(...)` identifies a BUILD file as Starlark.
