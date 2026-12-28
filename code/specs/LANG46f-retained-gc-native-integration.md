# LANG46f: Retained Twig frontend and GC native integration inputs

The original `dead_string_buffers_are_reclaimed_once_their_frame_is_gone`
integration test builds IIR directly. Preserve its three assertions byte for
byte, including the 13-byte helper result. It checks backend/runtime composition,
not the Twig parser frontend. Add a separate unmodified Twig source `(+ 20 22)`
through `twig_ir_compiler::compile_source`, native object generation, system
linking and execution; it must return 42 without rewriting that IIR.

The selected test must retain its four executable outputs in a fresh directory
under Cargo's target-contained temporary directory. Validate the absolute,
canonical target temporary root before creating the directory; fail if absent
or redirected. Keep the directory on success and failure. Other existing test
directory lifetimes remain unchanged. Generalize the build helper's directory
argument to a path capability without changing compilation or linking.

For these retained fixtures, read and validate the entire Linux x86-64 ELF
before launch, collect the actual child status, then compare the entire image
again before interpreting status. Persist a small per-fixture receipt. This is
finite input integrity and owning-wait evidence, not code authentication or a
proof of the full host toolchain. Compilation's ordinary temporary object/archive
workspace must be budgeted; retain the current generated runtime archive and all
selected whole ELF images before external log interpretation.

Run the exact original test through the genuine full Rust workspace with pinned
numeric tools and reviewed resource/ownership bounds. Include a current
production collector counterexample that safely refuses a full cycle; the
unchanged helper assertion must fail. Restore exact source and compare all whole
native images, recording any real differences rather than inventing equality.
Source admission, independent line/branch coverage, all source instances,
property/fuzz/hostile/applicable SAT, Miri, CI and release qualification remain
separate held obligations. No original Miri helper/target or quarantined target
reuse; no stale archive, source/test pruning, or weaker reclamation assertion.
