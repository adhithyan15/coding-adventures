---
category: Cryptography & security review
---

# Deterministic signing is not constant-time signing: check every secret path for branches, early exits and variable-length arithmetic

The from-scratch Rust `ed25519` crate passed every RFC 8032 vector while
`scalar_mul` added the point only for the 1 bits of the secret, and the mod L
reduction looped and compared according to the nonce and private scalar. It was
then used to sign with device keys. Correctness vectors cannot see timing, and
"deterministic signatures" or "complete addition formula" say nothing about it
(the TypeScript README claimed the latter as timing resistance).

For any from-scratch crypto, before it holds a real key:

- List the secret inputs and follow them. The scalar multiplication is the
  obvious leak; bignum reduction with `Vec`s that trim zero words is as bad.
- Write whether each path may vary. Verification on public data may.
- Keep the old variable-time code as a test-only reference, and test the new
  code against it on edge scalars (0, 1, L-1, L, 2^255-1, all ones).
- Record the field-operation sequence in test builds and assert it is equal
  across secrets, with a negative control showing the old code differs.
- Inspect the release assembly for branches, and smoke-test locally with a
  fixed-versus-random Welch t-test. Do not commit the timing test. Here key
  generation went from |t| = 57.6 to 1.2 and signing got faster.

The same review found that `sign` hashed the public key stored beside the seed.
A substituted one gives two signatures with one nonce and two challenges, which
reveals the private scalar. Derive the public key inside `sign`.
