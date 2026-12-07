# D186: Canonicalize the V9 fixture temp root

The V9 lemma integration fixture canonicalizes the trusted system temp
directory before placing its temporary manifest there. This lets the fixture
run when `TMPDIR` is a symlink while keeping the production no-follow writer
checks unchanged. Linux symlinked-temp-root reproductions pass across the six
affected prepared heads (#20470, #20483, #20498, #20499, #20512 and #20515);
#20525 inherits the fix. Native Windows and macOS CI remains per-head.
