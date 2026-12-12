---
category: Rust
---

# Compiler metadata can require procedural macro runtime metadata

The first isolated fixed rustc_private driver build refused the split driver
metadata stub and reported a missing derive_where dependency while resolving
rustc_interface. A metadata-only distribution snapshot is not necessarily a
complete driver-build input closure, even when the fixed source invokes no
external procedural macro. Retain the failed frame locally, refuse the build,
and specify a separately pinned trusted compiler-support closure before adding
runtime/static metadata assets. Keep that authority out of candidate analysis.
The driver dylib also needs its corresponding full metadata made available;
do not guess that an explicit shared-object extern provides all metadata.
Conversely, an rmeta-only exact-path extern resolves types but excludes the
dylib from linkage. Inspect pinned parse_externs and locator behavior: repeated
exact-path extern options name both files, with full rmeta resolved first.

The initial lesson scaffold prematurely guessed a linker-directory failure
before reading the retained diagnostics. Inspect the actual failure first and
name the lesson after the observed boundary, not an assumed cause.

The later manual rename also exceeded the lesson tool's derived slug length.
Use the tool-generated filename or a shorter title, and run lessons validate
after any rename; a plausible filename is not necessarily the canonical slug.
