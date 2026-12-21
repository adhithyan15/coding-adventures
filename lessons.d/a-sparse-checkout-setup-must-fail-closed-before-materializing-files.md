---
category: Repo policy / workflow reminders
---

# A sparse checkout setup must fail closed before materializing files

When a no-checkout worktree is intended to stay sparse, every setup step must
succeed before Git is asked to populate the index or working tree. A failed
pattern-file write followed by an unconditional `read-tree` can materialize
the full repository, exhaust inodes, and leave an incomplete worktree that
looks like unrelated tracked-file deletions.

Derive the sparse pattern path from the target worktree itself with
`git -C "$WT" rev-parse --git-path info/sparse-checkout`; do not guess the
main checkout's `.git` layout. Create the returned parent directory when
needed, set sparse-checkout configuration in that worktree, write the bounded
patterns, and read the resulting file back. Check its existence, line count,
and literal first patterns before any index or checkout operation. Use a
fail-fast script or separate checked commands; do not continue after a failed
write or configuration command. Only after the target worktree reports the
expected per-worktree settings and the pattern bytes match should the scoped
index/materialization command run. Then verify the selected paths, status,
byte budget, and inode headroom before editing.

If setup fails, stop. Inspect the exact worktree, its admin directory, index,
tracked-file identity, and disk/inode usage before any recovery. Do not remove,
reset, force-clean, or repopulate it based on an assumed `.git` path or on the
fact that the branch was just created.

For a new `--no-checkout` worktree, the worktree-private `info/` directory may not
yet exist. Create that owned metadata parent before writing its sparse patterns;
a missing parent is setup failure, not a source/test RED. Check effective
worktree configuration and measured bounds before the first materialization.

A prior worktree may contain real files hydrated outside its sparse pattern file.
Copying only those patterns omitted the Torch validator and1731 real Go BUILD/
module files in NN59 CI setup. Preflight the actual job argv/import/model files
and `go list -deps -test` source closure plus discovery/resolver metadata, against
candidate HEAD. Hydrate only those real bytes and retain missing-file/closure
diagnostics separately. Reuse an unchanged qualified compiler by input/artifact
identity; rerun affected steps rather than calling setup failure a model refusal.

A complete metadata/prefix-witness closure still need not contain the compiled
import-source closure. TF selector setup had real Go replacement metadata but
no directed-graph source. Derive and materialize every actual local REPLACE
source prefix before testing; do not fetch modules or fabricate witnesses.
New consumed contracts must also be selected and physically present before
preflight. A newly added NN63 rule had not yet been materialized; that missing
file was setup, not an intended workflow rejection.

Match the production interpreter flags. Adding `-I` to a direct `python3 -S
path/to/checker.py` command removes the script directory from import resolution
and can hide sibling helpers. Retain that invocation error separately, then use
the exact declared command and verify the corrected physical/tool profile;
import errors cannot count as semantic negative controls or model rejection.
