# vos-pool-any

`vos-pool-any` is the evidence-only full-choice implementation of
[`vos-pool-contract`](../vos-pool-contract/README.md). It carries an eight-bit
free-id mask and a raw `u8` allocation oracle. When the oracle names a free id,
`alloc` returns that id; otherwise it falls back to the lowest free id. Both
`alloc` and `free` preserve the raw oracle, and `alpha` drops it.

The crate is `no_std`, forbids unsafe code, has no normal Rust dependency
besides the contract, and is not shipped in an OS image. It has no policy or
canonical claim. Its `ghost` feature exposes only the evidence state image and
forwarding wrappers.

The behavior tests compare every mask/oracle allocation pair against an
independent Boolean-array model and exercise all free ids, including invalid
bytes. The generated Warrant evidence checks the two full-byte allocation and
abstraction claims and 64 oracle-chunk free claims. Each free claim covers
262,144 assignments; the 64 claims cover 16,777,216 distinct mask/id/oracle
triples.

A release-profile diagnostic run on checkpoint `60e3040928b824baf5aa7b84a63524c78b9ff3f6`
recorded 256/256 passing TAP entries and 16,974,338 exhaustive assignments,
including all 16,777,216 free-oracle cases. Its manifest SHA256 is
`0c8c8429c4649cc89fdbf43850fef62eaf8dd0bd5a2e7304e2b15b43a4656a85`. The
archive `/tmp/vos-pool-any-release-diagnostic-60e3040928` retains that manifest,
partial TAP output, and run provenance. This is diagnostic evidence only; the
corrected evidence-writer/pre-clean and optimized-test workflow is still
pending. The package has no SAT or compiled-code proof, and this evidence makes
no universal OS correctness claim. No sampling or narrower oracle domain is
used.
