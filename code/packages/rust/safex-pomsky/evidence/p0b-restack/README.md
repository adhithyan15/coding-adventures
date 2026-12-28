# P0b parent-first squash restack qualification

PR #23982 merged at exact head 436322b452b90de31dd6b2986a87673e4eb88622,
squash 56ca5cb462cc0b6088956e8dd073dc5eb340ac0d. Both required gates passed.
The pinned validation main is that squash. This is an ancestry/integration
qualification, with no frontend runtime, grammar, fixture or dependency grant
change from the qualified child 3321e975329efafe1deb0c60ad3884a18171c974.

The final parent head was already contained by the child. Before the `ours`
ancestry bridge, the workflow proved that merging S^ 3e964fd4... with final P
yields S's exact tree eefaf8cf..., S is an ancestor of pinned main, and P is
contained by the child. It merged final P first, then S^, then the justified
ancestry bridge, then main. No merge conflict required resolution. Exact receipts,
logs and both patches are retained; filtering only index/hunk offsets makes the
own-change patches identical. The complete frontend package tree and all 10
source/grammar/test blob identities remain unchanged at source checkpoint
b380d23c41ce5d731ce4d3d217e387784ac7ad37,
tree b9abab9c5535b965baa48039bb377eabface7b22.

Complete BUILD passed 12 unit + 5 integration + 2 doctests. Formatting, all-target
Clippy with warnings denied and shipping-library check passed. Capability
analysis passed 5 source files/46,335 bytes, with four explicit unanalyzed dependency
G-1 warnings; this is not whole-graph certification. Base-bound Cargo policy
passed 71 approved names/1,897 manifests, CI-S17's seven inherited exceptions remain
findings, package monkey policy found zero findings, and lessons passed.
No authority/dependency exception was widened. Windows BUILD was not rerun locally.

The private Cargo target was reused with one job, no incremental compilation,
no debug information, and test opt-level 2/debug assertions/overflow checks.
Held repository profile/build files were checked against HEAD, and protected P0c
unit/native/profile/export bytes against their immutable ready manifest. The
initial package-relative audit path failed; its corrected immutable-baseline
receipt and subsequent unchanged check are explicit. No profile file was edited.
P0c branch 5621a6ba... and its frozen native/source evidence remain preserved.

Historical P0b coverage stays bound to its original ae137a7 source and compiler,
not relabeled as a fresh whole-graph coverage run. Its unchanged CPU source blob
is 4d43b3664f9ddfd8e67f7fece343799ff6f9ceee. All three retained native executable
copies match their original identities; relocation metadata is retained here.
The new BUILD reexecutes the finite frontend source/IR/official-output contracts against
the inherited updated VM closure. These are not performance measurements or a
proof of complete language/VM behavior. Final independent review remains a
separate release gate; this record does not authorize a push or PR by itself.
