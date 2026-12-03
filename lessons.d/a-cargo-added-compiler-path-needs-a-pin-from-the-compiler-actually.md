category: Rust

# A Cargo-added compiler path needs a pin from the compiler actually selected

D174's native Windows build passed compiler/artifact admission, then refused
Cargo's third added `PATH` entry. The reported path had the Rustup toolchain
`bin` spelling and was outside the Cargo target tree and different from the
compiler's target-libdir. The run had not yet queried the active compiler's
sysroot, so it did not establish that spelling as the compiler's exact bin
directory or prove its runtime necessity. A separate negative fixture also
asserted the old generic refusal wording for an external `LD_LIBRARY_PATH`
entry even though the Windows guard correctly emitted its bounded diagnostic.

**Do instead:** ask the same effective `rustc` executable already selected by
Cargo for its sysroot and target-libdir in the existing bounded query slot.
Validate both spellings, host relationship, canonical identity, and every
component before deriving only `<sysroot>\bin` as an optional single `PATH`
pin. Admit no prefix, sibling, case/short-name alias, or new `LD_LIBRARY_PATH`
entry. Keep the external-path negative control and make its platform-specific
assertion match the actual bounded refusal diagnostic; never change the
assertion to expect admission.
