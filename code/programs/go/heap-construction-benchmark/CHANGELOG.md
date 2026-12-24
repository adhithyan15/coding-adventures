# Changelog

## Unreleased

- Windows runs `go test -race` again, as the Unix `BUILD` does. MB09 removed
  `-race` from `BUILD_windows` after a TSan `VirtualAlloc` error 87 that
  appeared while CI's build PATH made Ruby's MSYS2 UCRT64 gcc the cgo
  compiler (#22497). CI now verifies the cgo compiler and a `-race` build
  before any package builds.

## 0.1.0

- Add a paired repeated-push versus Floyd heap-construction experiment.
- Validate both full heap outputs against an independent sorted model before timing.
- Emit balanced portable reports using the shared Go collector for centralized
  report replay and cross-language comparison.
