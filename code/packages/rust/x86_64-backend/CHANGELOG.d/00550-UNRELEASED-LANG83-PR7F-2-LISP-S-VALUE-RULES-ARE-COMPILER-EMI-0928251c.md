## Unreleased — LANG83 PR7f-2 — Lisp's value rules are compiler-emitted IIR

- `V1_BUILTINS` drops `dyn_not`, `dyn_equal`, `dyn_truthy` and `dyn_to_exit_code`: they were Lisp's rules in the runtime, and the Lisp-family lowering now writes them as IIR. A module that still calls one is refused at compile time. Test `lisp_semantic_builtins_are_not_in_the_table`; `dyn_pair_test_tag_and_nil_lower` replaces the predicate/truthy and exit-code tests.

