# Changelog

## Unreleased

- Compose the existing Unix file-read session with live synthetic OS profiles
  and stateful RV32I board controls, keeping their transitions independent.
- Add an optional bounded live Core-cycle view over the shared D05 RV32I input;
  preserve the existing instruction-mode default and show native stage,
  retirement, stall, flush, and bypass observations.
- Declare all local package prerequisites for standalone builds on Unix and Windows.

## 0.1.0

- Add a browser console that steps through a First Edition Unix-inspired file read.
- Render the reusable TypeScript simulator's console and syscall trace.
