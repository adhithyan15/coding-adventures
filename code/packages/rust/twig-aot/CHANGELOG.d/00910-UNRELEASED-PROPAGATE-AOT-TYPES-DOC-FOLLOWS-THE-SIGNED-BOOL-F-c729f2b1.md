## Unreleased — `propagate_aot_types` doc follows the signed-`bool` fix (#18453)

- The doc comment on `propagate_aot_types` no longer says `cmp_lt_bool` is an
  unsigned comparison. Since #18453, the x86-64 and AArch64 backends compare
  a `bool`-suffixed op as signed. No code change.

