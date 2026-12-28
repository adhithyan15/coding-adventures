# Unreleased — early roots for Linux moving-minor entries

Direct GC/Twig minor compacting entries and the moving-minor safepoint branch
now use the initialized six-word incoming integer snapshot captured before
compiled Rust. Root construction preserves caller frames and global slots
while excluding collector scratch. The existing minor barrier attestation,
policy order, moving/pinning/rewriting algorithm and non-Linux paths remain.

Adds four real-policy native live-register/reclamation regressions, an actual
moving-minor collector case for snapshot/caller pinning and global relocation,
and an unattested-entry no-op control. A fixture pointer type error is corrected
and recorded separately; it is not behavioral red evidence. Non-moving minor,
incremental, other platforms, complete coverage and release qualification remain
outside this bounded change. See LANG46h.
