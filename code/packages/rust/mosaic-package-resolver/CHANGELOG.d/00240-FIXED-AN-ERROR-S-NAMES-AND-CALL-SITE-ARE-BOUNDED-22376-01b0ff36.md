### Fixed — an error's names and call site are bounded (#22376)

#22354 capped an error's `detail`. Nothing capped the names an error
holds, its call-site path, or the entries of a mount chain, and all of
them come from package and consumer text. One `Multiple` error from 100
call sites under a 720 KB path printed 72 MB (LOW, CWE-779/CWE-400).

- Every name an error holds is at most 128 bytes
  (`MAX_ERROR_NAME_BYTES`). A longer one keeps its first 96 bytes and its
  length: `prefix… (N bytes)`. This covers package, component, consumer,
  slot and identifier, and every entry of a cycle or a mount chain.
  `LayoutResolveError::bound_names` applies it when an error is recorded
  (`BindingCheck::push`, `CalleeScope::report`) and again to every error
  that `resolve`, `resolve_with_renames` and `check_dependencies` return.
- A call site is built from its path's last 8 segments
  (`MAX_CALL_SITE_SEGMENTS`), each cut the same way, after `… N more >`
  when segments were left out. The whole path is never joined.
- The count of errors left out saturates rather than wraps. This came
  from the #22372 review.

Tests: `tests/error_size.rs`, 9 tests, one per source of a long name: a
500 KB slot name, a 500 KB consumer layout name, a 720 KB call-site path,
a 300 KB package name and a 300 KB component name in a tag, and a 500 KB
identifier. Each test bounds every field and the printed size, and pins
the boundaries at the spec's own numbers: 128 bytes kept, 129 cut, for a
name and for a call-site segment, and 8 segments kept, 9 cut. All 9 fail
on the old code. Two earlier assertions expected the uncut path or name
and were updated (`tests/binding_walk.rs`, `tests/package_name.rs`).

Mutants: 13, all killed. Two more are expected survivors: removing either
layer of `bound_names` alone, on recording or on return, leaves the other
to bound the output.
