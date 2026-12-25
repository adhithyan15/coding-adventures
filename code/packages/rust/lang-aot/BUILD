# `lang-aot` had NO BUILD file, so the build tool never ran any of its tests in
# CI. That is how three red suites reached main unnoticed — including two that
# only turned up by running all 42 targets by hand.
#
# This runs the green ones now rather than waiting for the whole matrix to go
# green, so McCarthy's nine-backend uniformity and the ~30 per-backend suites are
# protected from here on. Every suite that needs an external toolchain
# (clang / java / dotnet+ilasm / erl / a macOS linker) gates on its presence and
# SKIPS when absent, so a CI host without them reports skips, not failures; the
# in-process suites (VM / JIT / WASM) always run.
#
# VM-049/VM-D028: `lang-aot`'s own bucket language is "rust", so before this
# line existed no PR touching only this crate ever set `needs_dotnet`, and
# `.github/workflows/ci.yml` only installs the real .NET SDK and restores the
# `ilasm` NuGet package (the CLR-real assembler `clr_real_*.rs`/
# `clr_real_macsyma.rs` need — see `tests/clr_support/mod.rs`) when that flag
# is set. Every CLR-real test still SKIPPED cleanly without it (correct tool
# gating), but a PR that only touches `lang-aot` never actually proved real
# CoreCLR execution on its own merge-gate CI — only a forced main-branch full
# build did. This declaration is what VM-032/VM-036 already established for
# Windows native execution, applied to the CLR-real column.
# needs-toolchain: dotnet
# Macsyma and McCarthy conformance execute emitted BEAM modules with erl.
# CI installs Erlang through its Elixir/setup-beam toolchain gate.
# needs-toolchain: elixir
# nib_conformance below requires the JVM column.
# needs-toolchain: java
#
# ONE COMMAND, ONE LINE — DO NOT REFORMAT WITH BACKSLASH CONTINUATIONS. The
# build tool reads a BUILD file with `readLines` (build-tool/internal/discovery),
# which splits on newlines and runs EACH LINE as its own `sh -c`. A trailing `\`
# is not honoured: the first revision of this file wrapped the target list over
# 40 lines, so CI silently ran only `cargo test -p lang-aot --lib` (15 tests) and
# then failed ~40 bogus commands with `sh: --: invalid option`. It looked like
# the suites were being watched when none of them were.
#
# Every CI-green test target is explicitly protected. Keep this list complete: an
# omitted target still compiles in the check step, but its assertions do not run
# in CI. A bare `cargo test -p lang-aot` would make an accidental omission harder
# to review.
#
# THAT WARNING HAS ALREADY BEEN MISSED ONCE. The CLR09-CLR16 campaign
# (2026-09-19..20) added four test targets -- clr_long_branches,
# clr_source_typed, clr_strict_flow, clr_typed_scalars, 19 tests between them --
# and none were added here, because this file was last touched 2026-09-07. They
# compiled in the check step and silently asserted nothing in CI for the whole
# campaign. They are in the list below now.
#
# The failure mode is structural, not careless: adding a `tests/*.rs` file is a
# complete, working, locally-green change, and nothing in the toolchain reports
# that a new target went unprotected. If you add a test target to this crate,
# add it to the `cargo test` line below in the SAME commit.
#
cargo test -p lang-aot --lib --test cargo_archive_path --test array_ref_tracing --test beam_array_len --test beam_cons --test beam_emit --test beam_predicates --test beam_symbols_lambda --test cil_cons --test cil_emit --test cil_lambda --test cil_predicates --test cil_symbols --test clr_long_branches --test clr_real_cons --test clr_real_lambda --test clr_real_macsyma --test clr_real_predicates --test clr_real_scalar --test clr_real_symbols --test clr_source_typed --test clr_strict_flow --test clr_typed_scalars --test conformance --test e6d2b_dynamic_arith --test end_to_end_smoke --test e6d6_llvm_records --test e6d6b_union_match_tagged --test e6d7a_wasm_closures --test historical_round_trip --test jit_mccarthy --test jvm_cons --test jvm_emit --test jvm_lambda --test jvm_predicates --test jvm_symbols --test llvm_cond --test llvm_cons --test llvm_gc_completion --test llvm_gc_write_barrier --test llvm_lambda --test llvm_predicates --test llvm_scalar --test llvm_symbols --test macos_native_lisp --test macsyma_conformance --test metacircular --test vm_gc_reclamation --test wasm_emit --test wasm_memory_growth --test op_conformance
#
# `lang_matrix` is deliberately NOT run here (#22957): it is too heavy for every
# PR. Run code/scripts/lang-matrix-local.sh before pushing a change that could
# move it; .github/workflows/iir-main-reconcile.yml runs the same set on main.
# The filter list and its inventory guard live in that script. Do not add a
# `lang_matrix` line back to this file.
# nib-conformance (#21487): the Nib reference interpreter against all eight
# backends on full-width values. It re-runs every (program, backend) cell and
# fails if the regenerated ledger differs from the committed
# tests/nib_conformance/nib-conformance-results.json in either direction, so a
# fix must be recorded with NIB_CONFORMANCE=gen. As in lang_matrix, an absent
# toolchain is the only legitimate skip: its cells are `not-run (tool missing: X)`,
# printed as SKIP lines and left out of the comparison, while every cell that ran
# must match exactly. NIB_CONFORMANCE_REQUIRE_TOOLS names the columns that must
# not skip on this host: the in-process ones and the managed ones whose
# toolchains this BUILD declares above (needs-toolchain: java, dotnet, elixir
# which supplies erl), so a CI host that lost one fails instead of passing on
# skips. native is not named: the harness itself requires it on linux and macOS
# (parse_required), and it can never run on a Windows host (no native linker
# column there), where naming it would fail every run. llvm is not required:
# nothing here declares clang (lang_matrix skips it when absent too).
# JAVA_TOOL_OPTIONS/_JAVA_OPTIONS are not cleared here: the harness removes
# both from every `java` child it spawns (runners.rs java_cmd), and an empty
# inline assignment is not a form cmd /C can run on Windows.
NIB_CONFORMANCE_REQUIRE_TOOLS=wasm,vm,jit,jvm,clr,beam cargo test -p lang-aot --test nib_conformance -- --nocapture
