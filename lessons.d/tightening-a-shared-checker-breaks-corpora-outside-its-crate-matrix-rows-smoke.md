---
category: Testing & coverage
---

# Tightening a shared checker breaks corpora outside its crate (matrix rows, smoke tests, ledgers), so run every dependent's whole suite, not just its unit tests

Making the Nib type checker enforce NIB00 (#21481) passed its own tests and the
tests of the eight crates that depend on it directly, and then broke tests in
`lang-aot`, which only depends on it through the IIR compiler: the cross-backend
matrix rows, the RV32 smoke tests and the CIL/CLR tests used `*`, `/`, `%`,
`while` and `print` as a convenient vehicle for exercising a *backend*, and the
test snippets with no `main` were refused too. `cargo test -p` on the direct
dependents does not see these; the first full `lang_matrix` run did, and it
stops at the first failure.

What to do: before pushing a checker that refuses more, run `cargo tree -i
<crate> -e normal,dev` and the whole BUILD list of every crate that reaches it,
and grep the corpora for the forms being removed (`*`, `while`, `print(`)
instead of waiting for the matrix to report one row at a time. Fix a test
program that is genuinely ill-typed (give it a `main`, use a legal form), keep
the backend coverage by another route, and never weaken the checker or delete
the test.

Follow-up: the same change then failed CI in `x86-simulator` (a `lang_matrix_x86`
row compiled Nib `84 / 2` to reach the x86 unsigned `div`), and would have failed
on macOS in `jit-loader-macos` (a test program with no `main`). Both crates reach
Nib only as dev-dependencies, and the macOS test is `cfg`-gated, so a Linux run
of the "known" dependents never compiles it. `cargo tree -i` must include
dev-dependency edges and be read across every workspace member; also grep the
whole tree (`grep -rlE 'Language::Nib|nib_iir_compiler::|nib_compiler::' --include=*.rs`)
and read the hits in platform-gated tests by eye, since they cannot run here.
