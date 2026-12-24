# Changelog

## Unreleased

- Windows runs `go test -race` again, as the Unix `BUILD` does. MB09 removed
  `-race` from `BUILD_windows` after a TSan `VirtualAlloc` error 87 that
  appeared while CI's build PATH made Ruby's MSYS2 UCRT64 gcc the cgo
  compiler (#22497). CI now verifies the cgo compiler and a `-race` build
  before any package builds.

## 0.1.0

- Add a bounded checked priority queue and bottom-up construction from a slice.
- Preserve the existing `MinHeap` API while clearing removed references and
  guarding child-index arithmetic.
- Add independent model histories, boundary tests, seeded runs, and fuzzing.
