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
# The isolated JVM helper-artifact test uses the fixed Temurin 21 profile.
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
# add it to line 45 in the SAME commit.
#
# `lang_matrix` stays a filtered target (see the VM-065 audit below), but since
# 2026-10-19 its filters include the full-corpus aggregate. The two ALGOL reds
# that kept the aggregate out are fixed: native AOT refused captured 4-D array
# formals (VM-D005: x86_64-backend had no stack-passed arguments), and the JVM
# raised `VerifyError: Stack size too large` on captured 3-D/4-D real arrays
# (#12032: iir-to-jvm-class-file declared a fixed max_stack).
cargo test -p lang-aot --lib --test cargo_archive_path --test array_alloc_bounds --test array_ref_tracing --test beam_array_len --test beam_cons --test beam_emit --test beam_predicates --test beam_symbols_lambda --test byte_tape_bounds --test cil_cons --test cil_emit --test cil_lambda --test cil_predicates --test cil_symbols --test clr_long_branches --test clr_real_cons --test clr_real_lambda --test clr_real_macsyma --test clr_real_predicates --test clr_real_scalar --test clr_real_symbols --test clr_source_typed --test clr_strict_flow --test clr_typed_scalars --test conformance --test e6d2b_dynamic_arith --test end_to_end_smoke --test e6d6_llvm_records --test e6d6b_union_match_tagged --test e6d7a_wasm_closures --test historical_round_trip --test jit_mccarthy --test jvm_cons --test jvm_emit --test jvm_lambda --test jvm_predicates --test jvm_symbols --test llvm_cond --test llvm_cons --test llvm_gc_completion --test llvm_gc_write_barrier --test llvm_lambda --test llvm_predicates --test llvm_scalar --test llvm_symbols --test macos_native_lisp --test macsyma_conformance --test metacircular --test vm_gc_reclamation --test wasm_emit --test wasm_memory_growth --test op_conformance
# `lang_matrix` is intentionally not run unfiltered: the ALGOL full-matrix
# owner exclusion remains. Run the 80-test reviewed selector union plus its
# inventory guard by exact names. The guard applies the historical substring
# selectors to libtest's compiled --list output and checks all BUILD groups.
# Exact filters that match zero tests succeed silently; keep the guard in this
# command so selection drift fails CI. Group counts are 76 + 2 + 1 + 1 + 1;
# the final isolated test checks fixed-JDK helper artifacts and private copies.
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- algol_out_of_range_entier_traps_on_every_available_standard_backend build_filter_inventory_matches_intended_test_set feature_coverage_doc_counts_match_programs_source javascript_reference_errors_trap_after_output_on_every_available_backend javascript_rows_agree_with_the_host_node_oracle javascript_rows_pass_the_lang83_check_on_all_nine_backends javascript_rows_run_on_every_available_backend javascript_rows_run_their_corpus_case javascript_rows_run_with_their_call_free_number_helpers_compiled_by_the_jit mixed_print_i64_and_print_str_output_is_one_ordered_stream_on_every_available_backend perl_rows_agree_with_the_host_perl_oracle perl_rows_pass_the_lang83_check_on_all_nine_backends perl_rows_run_on_every_available_backend perl_rows_run_their_corpus_case portable_text_stdout_accepts_lf_and_crlf portable_text_stdout_basic_multiline_runs_on_available_backends portable_text_stdout_beam_arithmetic_immediates portable_text_stdout_beam_comparison_and_move_immediates portable_text_stdout_beam_putchar_preserves_loop_state portable_text_stdout_brainfuck_beam_corpus portable_text_stdout_brainfuck_beam_input portable_text_stdout_brainfuck_beam_raw_bytes portable_text_stdout_clr_input_more_peek portable_text_stdout_clr_numeric_eof portable_text_stdout_cobol_beam_boolean_and_evaluate portable_text_stdout_cobol_beam_condition_names_and_evaluate portable_text_stdout_cobol_beam_control_rounding portable_text_stdout_cobol_beam_initial_output portable_text_stdout_cobol_beam_inspect_remaining portable_text_stdout_cobol_beam_inspect_tallying_replacing portable_text_stdout_cobol_beam_pointer_overflow portable_text_stdout_cobol_beam_refmod_move_and_trap portable_text_stdout_cobol_beam_regions_selfmove portable_text_stdout_cobol_beam_signed_and_algebra portable_text_stdout_cobol_beam_string_ops_and_refmod portable_text_stdout_cobol_beam_string_size_and_delimiter portable_text_stdout_cobol_beam_unstring_and_delimiter portable_text_stdout_cobol_region_intersection portable_text_stdout_dartmouth_basic_beam_arrays_and_data portable_text_stdout_dartmouth_basic_beam_general_arithmetic_and_control_flow portable_text_stdout_dartmouth_basic_beam_input portable_text_stdout_dartmouth_basic_beam_math_builtins portable_text_stdout_dartmouth_basic_beam_neg_and_pow portable_text_stdout_dartmouth_basic_beam_numeric_baseline portable_text_stdout_dartmouth_basic_beam_rnd portable_text_stdout_dartmouth_basic_beam_string_arrays portable_text_stdout_dartmouth_basic_beam_strings portable_text_stdout_flow_matic_beam_output portable_text_stdout_flow_matic_beam_read_item_and_eof portable_text_stdout_generic_input_more_peek portable_text_stdout_input_more_peek portable_text_stdout_jvm_input_more_peek portable_text_stdout_nib_beam_corpus portable_text_stdout_oct_beam_corpus portable_text_stdout_preserves_content_and_brainfuck_bytes portable_text_stdout_wasm_input_more_peek proven_columns_do_not_silently_skip python_rows_agree_with_the_host_python_oracle python_rows_are_py_int_print_corpus_cases python_rows_pass_the_lang83_check_on_all_nine_backends python_rows_run_on_every_available_backend python_rows_run_their_corpus_case ruby_rows_agree_with_the_host_ruby_oracle ruby_rows_are_rb_int_puts_corpus_cases ruby_rows_pass_the_lang83_check_on_all_nine_backends ruby_rows_run_on_every_available_backend ruby_rows_run_their_corpus_case t7_differential_random_basic_conditionals_agree t7_differential_random_basic_llvm_link_args_include_linux_libm t7_differential_random_basic_loops_agree t7_differential_random_basic_print_agree t7_differential_random_u8_expressions_agree trap_kinds_are_read_from_every_columns_stderr twig_beam_dynamic_arith_list_ops_and_closures twig_beam_match_union twig_beam_string_ops --exact
# Keep MacroOct's identity-oracle diagnostics visible on failure.
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- macrooct_compiles_every_oct_corpus_row_byte_identically macrooct_rows_lower_to_iir_identical_to_hand_expanded_oct --exact --nocapture
# These two tests share process-global environment/panic-hook state; isolate
# them so the cell selector cannot shrink the full-matrix sweep.
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- every_backend_name_round_trips_through_the_single_cell_env_var --exact
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- matrix_every_proven_cell_agrees --exact --nocapture
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- jvm_runtime_helper_artifacts_match_and_remain_private --exact --nocapture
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
# brainfuck-conformance (BF08, #23329): a Brainfuck corpus on all eight engines,
# compared byte for byte against tests/brainfuck_conformance/ledger.json, which
# fails on a regression and on an unrecorded fix. Tool rules as for
# nib-conformance above; off x86-64 Linux only vm, jit and wasm are compared.
BRAINFUCK_CONFORMANCE_REQUIRE_TOOLS=wasm,vm,jit,jvm,clr,beam cargo test -p lang-aot --test brainfuck_conformance -- --nocapture
