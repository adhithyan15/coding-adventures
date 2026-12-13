---
category: Testing & coverage
---

# Compiler profile controls must exclude every explicitly classified runtime tool

VER35bq added two fixed LLVM version-only runtime cases and correctly refused
them from Rust compiler argument generation. Two older all-profile tests
excluded only native definition-driver cases, so the full suite called
`_rustc_argv` on LLVM tools and failed. Preserve every original compilation
assertion and explicitly exclude both closed runtime families from those two
compiler-only loops. The new LLVM controls independently require that both
version tools refuse compiler invocation and instrumented profile capture;
do not add a fake Rust command or loosen the runtime classifier to satisfy an
outdated test partition. Rerun the full suite after adding any profile family.

Separately versioned modular native builds also expand the closed trusted build
family while preserving the old three-entry DRIVER_BUILDS set. All-profile
non-build assertions must subtract the complete ALL_DRIVER_BUILDS union; keep
an independent assertion of the original legacy set and exact old vectors.
The two new recipes independently require bootstrap/hir/coverage settings and
refusal from every earlier capture selector, rather than faking ordinary Rust
commands to satisfy a stale classification.
