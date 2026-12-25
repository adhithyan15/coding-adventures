#!/usr/bin/env bash
# =============================================================================
# lang-matrix-local.sh -- run lang-aot's `lang_matrix` suite outside PR CI.
# =============================================================================
#
# `lang_matrix` executes the LANG VM program corpus on every backend: the
# interpreter, JIT, WASM, native, LLVM, JVM, CLR and BEAM.  It is slow and
# needs many toolchains, so it is NOT part of per-PR CI (#22957).  It runs:
#
#   * here, on your machine, before you push a change that could move it;
#   * on `main` only, from .github/workflows/iir-main-reconcile.yml.
#
# Usage:
#   code/scripts/lang-matrix-local.sh               the reviewed filtered set
#   code/scripts/lang-matrix-local.sh --full        every test in the target
#   code/scripts/lang-matrix-local.sh --only NAME   tests whose name contains NAME
#   ... --allow-missing   run even if a toolchain is absent (its cells skip)
#
# Exit status: 0 pass, 1 test failure, 2 bad usage, 3 missing toolchain.
#
# THE FILTERED SET IS DEFINED BY THIS FILE.  The test
# `build_filter_inventory_matches_intended_test_set` (in tests/lang_matrix.rs)
# reads this script, parses the five commands in the "filtered set" block below,
# and checks them against libtest's compiled listing.  So each of those five
# commands stays on ONE unindented line with its environment prefix, and no
# other line in this file (comments included) may spell the command the same
# way: the other modes say `--package` instead of `-p` for that reason.
#
# Exact filters that match zero tests succeed silently, which is why the
# inventory guard is part of the set.

set -uo pipefail

usage() { sed -n '/^# Usage:/,/--allow-missing/{s/^# \{0,1\}//;p;}' "$0"; }

mode=filtered
only=""
allow_missing=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --full) mode=full ;;
    --only)
      [[ $# -ge 2 && -n "$2" && "$2" != -* ]] || { echo "--only needs a test name" >&2; exit 2; }
      mode=only
      only="$2"
      shift
      ;;
    --allow-missing) allow_missing=1 ;;
    -h | --help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)" || exit 2
cd "$repo_root/code/packages/rust" || exit 2

# A JVM prints "Picked up JAVA_TOOL_OPTIONS: ..." on stderr, which the JVM
# column parses, and either variable also disables the fixed helper cache.
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS

# ── Toolchain report ────────────────────────────────────────────────────────
#
# The tests themselves skip a column whose tool is absent.  That is right for a
# test and wrong for a reconciliation, which would pass while checking less, so
# say what is missing before running and refuse unless told otherwise.
missing=()
need() { # need <command> <what goes unchecked without it>
  command -v "$1" >/dev/null 2>&1 || missing+=("$1: $2")
}
command -v cargo >/dev/null 2>&1 || { echo "cargo is required" >&2; exit 3; }
need cc "native column"
need clang "LLVM column"
need java "JVM column"
need javac "JVM column"
need dotnet "CLR column"
need erl "BEAM column"
need node "JavaScript host oracle"
need ruby "Ruby host oracle"
need perl "Perl host oracle"
need python3 "Python host oracle"
if ! command -v ilasm >/dev/null 2>&1 &&
  [[ -z "$(find "${HOME}/.nuget/packages" -iname ilasm -type f 2>/dev/null | head -n 1)" ]]; then
  missing+=("ilasm: CLR column (restore runtime.<rid>.Microsoft.NETCore.ILAsm, see iir-main-reconcile.yml)")
fi
if [[ ${#missing[@]} -gt 0 ]]; then
  echo "MISSING TOOLCHAINS -- these would be skipped, not checked:" >&2
  printf '  - %s\n' "${missing[@]}" >&2
  if [[ $allow_missing -eq 0 ]]; then
    echo "Install them, or pass --allow-missing to run without them." >&2
    exit 3
  fi
else
  echo "All lang_matrix toolchains found."
fi

# Run every group even if an earlier one fails, so one run reports everything.
failed=0
trap 'failed=1' ERR

if [[ $mode == filtered ]]; then
# ── filtered set (parsed by the inventory guard) ────────────────────────────
# Safe exact selectors plus the guard itself.
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- algol_out_of_range_entier_traps_on_every_available_standard_backend build_filter_inventory_matches_intended_test_set feature_coverage_doc_counts_match_programs_source javascript_reference_errors_trap_after_output_on_every_available_backend javascript_rows_agree_with_the_host_node_oracle javascript_rows_pass_the_lang83_check_on_all_nine_backends javascript_rows_run_on_every_available_backend javascript_rows_run_their_corpus_case javascript_rows_run_with_their_call_free_number_helpers_compiled_by_the_jit mixed_print_i64_and_print_str_output_is_one_ordered_stream_on_every_available_backend perl_rows_agree_with_the_host_perl_oracle perl_rows_pass_the_lang83_check_on_all_nine_backends perl_rows_run_on_every_available_backend perl_rows_run_their_corpus_case portable_text_stdout_accepts_lf_and_crlf portable_text_stdout_basic_multiline_runs_on_available_backends portable_text_stdout_beam_arithmetic_immediates portable_text_stdout_beam_comparison_and_move_immediates portable_text_stdout_beam_putchar_preserves_loop_state portable_text_stdout_brainfuck_beam_corpus portable_text_stdout_brainfuck_beam_input portable_text_stdout_brainfuck_beam_raw_bytes portable_text_stdout_clr_input_more_peek portable_text_stdout_clr_numeric_eof portable_text_stdout_cobol_beam_boolean_and_evaluate portable_text_stdout_cobol_beam_condition_names_and_evaluate portable_text_stdout_cobol_beam_control_rounding portable_text_stdout_cobol_beam_initial_output portable_text_stdout_cobol_beam_inspect_remaining portable_text_stdout_cobol_beam_inspect_tallying_replacing portable_text_stdout_cobol_beam_pointer_overflow portable_text_stdout_cobol_beam_refmod_move_and_trap portable_text_stdout_cobol_beam_regions_selfmove portable_text_stdout_cobol_beam_signed_and_algebra portable_text_stdout_cobol_beam_string_ops_and_refmod portable_text_stdout_cobol_beam_string_size_and_delimiter portable_text_stdout_cobol_beam_unstring_and_delimiter portable_text_stdout_cobol_region_intersection portable_text_stdout_dartmouth_basic_beam_arrays_and_data portable_text_stdout_dartmouth_basic_beam_general_arithmetic_and_control_flow portable_text_stdout_dartmouth_basic_beam_input portable_text_stdout_dartmouth_basic_beam_math_builtins portable_text_stdout_dartmouth_basic_beam_neg_and_pow portable_text_stdout_dartmouth_basic_beam_numeric_baseline portable_text_stdout_dartmouth_basic_beam_rnd portable_text_stdout_dartmouth_basic_beam_string_arrays portable_text_stdout_dartmouth_basic_beam_strings portable_text_stdout_flow_matic_beam_output portable_text_stdout_flow_matic_beam_read_item_and_eof portable_text_stdout_generic_input_more_peek portable_text_stdout_input_more_peek portable_text_stdout_jvm_input_more_peek portable_text_stdout_nib_beam_corpus portable_text_stdout_oct_beam_corpus portable_text_stdout_preserves_content_and_brainfuck_bytes portable_text_stdout_wasm_input_more_peek proven_columns_do_not_silently_skip python_rows_agree_with_the_host_python_oracle python_rows_are_py_int_print_corpus_cases python_rows_pass_the_lang83_check_on_all_nine_backends python_rows_run_on_every_available_backend python_rows_run_their_corpus_case ruby_rows_agree_with_the_host_ruby_oracle ruby_rows_are_rb_int_puts_corpus_cases ruby_rows_pass_the_lang83_check_on_all_nine_backends ruby_rows_run_on_every_available_backend ruby_rows_run_their_corpus_case t7_differential_random_basic_conditionals_agree t7_differential_random_basic_llvm_link_args_include_linux_libm t7_differential_random_basic_loops_agree t7_differential_random_basic_print_agree t7_differential_random_u8_expressions_agree trap_kinds_are_read_from_every_columns_stderr twig_beam_dynamic_arith_list_ops_and_closures twig_beam_match_union twig_beam_string_ops --exact
# Keep MacroOct's identity-oracle diagnostics visible on failure.
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- macrooct_compiles_every_oct_corpus_row_byte_identically macrooct_rows_lower_to_iir_identical_to_hand_expanded_oct --exact --nocapture
# These two share process-global environment/panic-hook state; isolate them so
# the cell selector cannot shrink the full-matrix sweep.
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- every_backend_name_round_trips_through_the_single_cell_env_var --exact
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- matrix_every_proven_cell_agrees --exact --nocapture
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test -p lang-aot --test lang_matrix -- jvm_runtime_helper_artifacts_match_and_remain_private --exact --nocapture
elif [[ $mode == full ]]; then
# Everything, with the env-var test isolated for the reason given above.
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test --package lang-aot --test lang_matrix -- --skip every_backend_name_round_trips_through_the_single_cell_env_var
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test --package lang-aot --test lang_matrix -- every_backend_name_round_trips_through_the_single_cell_env_var --exact
else
LANG_MATRIX_JVM_HELPER_CACHE=fixed-temurin21 cargo test --package lang-aot --test lang_matrix -- "$only" --nocapture
fi

exit "$failed"
