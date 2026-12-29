---
category: Rust
---

# A firmware binary that misses its linker script links to an empty image with only a warning

`board-vm-uno-r4-firmware`'s `build.rs` passed `-Tlink.x` to each firmware
binary by name. `uno-r4-wifi-ejected-blink` was not on the list. Without the
script, `rust-lld` found no entry point, `--gc-sections` discarded every
function, and the build **succeeded**, writing an ELF with no `.text`. The only
sign was `warning: linker stderr: rust-lld: cannot find entry symbol _start`.
The image was counted as "links in release" until someone listed its sections.

The fix is to list it, and to make the list checkable: it lives in a file that
`build.rs` and a host test both include, and the test fails for any `[[bin]]`
or `src/bin` source that is neither firmware nor a named host tool.

- A successful firmware link is not evidence of a firmware image. Check that
  `.vector_table` and `.text` exist, with `llvm-size -A`.
- Treat `cannot find entry symbol` from an embedded target as an error.
- A per-binary `cargo:rustc-link-arg-bin` list needs a test that reads the
  binaries Cargo will build, including undeclared ones under `src/bin`.
