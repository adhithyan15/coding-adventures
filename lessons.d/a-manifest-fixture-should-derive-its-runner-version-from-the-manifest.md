---
category: Testing & coverage
---

# A manifest fixture should derive its runner version from the manifest

**What went wrong.** Two lane-loader tests searched for the literal Python
version `3.13.18` before changing `toolchain.version`. The failing merged manifest contained `3.12.14`, while the test expected
`3.13.18`; the available CI output does not establish which Python interpreter
was installed. One test failed its fixture precondition and the other performed
no mutation at all. The production manifest and loader were correct; the tests
had coupled themselves to one observed manifest value.

**Fix.** Read the version through the parsed manifest, change only that field,
and compare the parsed manifest with that field removed before and after the
mutation. Exercise both observed manifest versions and a third synthetic value, and
assert the mutation actually changed the version. Keep a separate name-change control
because the digest intentionally ignores the version but includes the name.

**Do differently.** A test that varies a manifest field should locate that field
structurally and prove the intended mutation happened. A successful string
replacement or a valid-looking fixture is not evidence that the target field
changed.
