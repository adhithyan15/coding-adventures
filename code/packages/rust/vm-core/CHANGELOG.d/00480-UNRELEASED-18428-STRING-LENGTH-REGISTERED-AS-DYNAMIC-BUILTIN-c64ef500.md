## Unreleased — #18428 — `string-length` registered as dynamic builtin

- Pre-registered builtin `"string-length"` on `BuiltinRegistry`: checks that its operand is `Value::Str`, returns byte count as `Value::Int`, and refuses non-strings with `TypeError` (`expected: "str"`).
- Tests: `builtins::tests::string_length_builtin_counts_bytes_and_refuses_non_strings`.

