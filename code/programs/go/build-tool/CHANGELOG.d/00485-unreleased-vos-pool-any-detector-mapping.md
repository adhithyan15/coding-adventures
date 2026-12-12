## Fixed

- Removed the Any branch's repository-input consumer row for `rust/vos-pool-bitmap`, which was not present in that branch's discovered package set. The unmatched shared VOS-tool matcher made the detector reject ordinary VOS edits. Added a regression that checks actual discovered packages, build roots and consumer selection, while retaining strict failure for a missing real consumer.
