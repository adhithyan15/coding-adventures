# Keep OCaml CI contracts current with adaptive PR sharding

The fail-closed OCAML03 digest now pins the root- and architecture-reviewed CI
planner block that adds adaptive Linux PR shards. OCaml routing, bootstrap,
setup, and serialization checks remain in force. The worker-serialization
negative fixture now injects its `-jobs 1` case at the live array-based build
command site, so the existing rejection is exercised against current workflow
syntax.
