# Changelog

All notable changes to the `daw-studio-ffi` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-13

### Added
- Initial confined C-ABI implementation of `DAW07` (`rust/daw-studio-ffi`) wrapping `daw-studio-engine`.
- Added opaque `DawStudioHandle` and C/C++ header `include/daw_studio_ffi.h` declaring status codes and all 8 entry points (`daw_studio_create`, `daw_studio_destroy`, `daw_studio_load_json`, `daw_studio_save_json`, `daw_studio_render_stereo`, `daw_studio_bounce_wav`, `daw_studio_last_error`, `daw_studio_free_bytes`).
- Added warrant-aligned pure validators (`check_non_null`, `check_stereo_frames`, `check_project_bytes`, `check_no_overlap`) mirroring `daw-studio-ffi.warrant` (`code/specs/daw-studio-ffi.warrant`).
- Enforced `#![deny(unsafe_op_in_unsafe_fn)]`, strict `unsafe` confinement to the 8 `extern "C"` boundary functions, `catch_unwind` at every entry point, thread-local `daw_studio_last_error` with UTF-8 boundary truncation, volatile zero-on-free in `daw_studio_free_bytes`, and idempotent double-destroy safety via NULL-writing out-pointer in `daw_studio_destroy`.
- Added unit tests and hostile FFI safety / roundtrip tests in `tests/test_ffi_safety.rs`.
- Declared `ffi:call:daw_studio_ffi` with `unsafe_code` and `foreign_linkage` `banned_construct_exceptions` in `required_capabilities.json` (zero OS/filesystem/network/process/env access).
