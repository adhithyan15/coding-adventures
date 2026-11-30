## V9 fixture temp-root portability

The V9 lemma integration fixture now canonicalizes the trusted system temp directory before creating its scratch crate. This lets the fixture run when `TMPDIR` resolves through a symlink while leaving production no-follow checks and their refusal cases unchanged. The same fixture-only correction is being propagated to the prepared D005a branches.
