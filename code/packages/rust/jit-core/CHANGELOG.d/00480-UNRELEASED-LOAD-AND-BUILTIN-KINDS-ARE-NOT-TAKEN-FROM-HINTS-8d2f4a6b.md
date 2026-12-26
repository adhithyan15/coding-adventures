## Unreleased — a load's hint does not decide its kind

`GenericCirJit` compiled an integer-hinted `global_load` as integer-only, so a well-typed Oct program with a `static f: bool` aborted mid-run with `CompiledKindMismatch`. Now:

- every compiled load takes an `Int` or a `Bool` and its register is of unknown kind, so a function that observes that kind (`ret`, a global, a builtin, equality, the tape) is refused before it runs and is interpreted;
- only an integer or `bool` hint compiles a load (`f64`, `str`, `any` do not);
- `specialise` types `global_load` and `call_builtin` results by the static `type_hint` alone, never by the profile, so `CALL_BUILTIN_BOOL` follows a declared `bool` only; an `any`-typed builtin result is of unknown kind.
