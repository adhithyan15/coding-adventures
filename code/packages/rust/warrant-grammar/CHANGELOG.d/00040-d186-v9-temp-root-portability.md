## V9 fixture temp-root portability

The V9 lemma integration fixture now canonicalizes the trusted system temp directory before creating its scratch crate. This lets the fixture run when `TMPDIR` resolves through a symlink while leaving production no-follow checks and their refusal cases unchanged. Linux symlink-root reproductions pass for #20470, #20483, #20498, #20499, and the current #20512/#20515 candidates; native Windows and macOS CI remain pending.
