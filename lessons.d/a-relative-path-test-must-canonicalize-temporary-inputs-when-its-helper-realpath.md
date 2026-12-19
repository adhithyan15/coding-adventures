---
category: Testing & coverage
---

# A relative-path test must canonicalize temporary inputs when its helper realpaths bases

`os.path.realpath(base)` does not canonicalize a separate `resolved` argument.
On macOS, a test fixture under `/var/folders/...` can remain lexically under
`/var` while the helper resolves the base through `/private/var`. The helper
then correctly treats the lexical input as outside its canonical base, and a
test fails only on macOS.

When a test owns the temporary directory, resolve that root once before
constructing both the input and the base. Keep exact relative-output assertions
and the outside-base absolute-path control. Do not add redundant path resolution
to the production helper when its caller already supplies the resolved input.
