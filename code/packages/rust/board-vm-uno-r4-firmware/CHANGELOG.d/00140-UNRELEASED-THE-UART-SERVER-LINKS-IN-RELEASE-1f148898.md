## Unreleased — the UART server links in release

- `BUILD` and `BUILD_windows` link `uno-r4-wifi-uart-server` in release, not
  in the dev profile, where it has overflowed flash since the runtime's
  inlining work. The dev `--lib` cross-build stays.
