# D186: Canonicalize the V9 fixture temp root

The V9 lemma integration fixture now canonicalizes the trusted system temp
directory before placing its temporary manifest there. This lets the fixture
run when `TMPDIR` is a symlink while keeping the production no-follow writer
checks unchanged. Linux symlinked-temp-root reproductions pass for #20470,
#20483, and #20498; native Windows and macOS CI remain pending.
