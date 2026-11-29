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
abstraction claims and 64 oracle-chunk free claims. Each free claim's planned
product is 262,144 assignments; the 64 claims cover 16,777,216 distinct
mask/id/oracle triples. Those products are expected counts until the generated
evidence run records measurements. No sampling or narrower oracle domain is
used.
