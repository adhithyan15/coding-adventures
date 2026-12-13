# HASH00: hash-package VER-adoption roadmap

121 cryptographic hash packages (sha256, sha512, sha384, sha1, md5,
blake2b, hmac, hash-functions) ship across 17 language lanes. Only 3
meet the full VER bar (rust hash-functions, sha1, sha256 — the WX-F
fallible pilot). Everything CAS, Merkle, and transparency builds on
top of hashes inherits whatever these packages fail to prove, so the
uplift order follows the dependency chain, not the alphabet.

## The bar (per package)

- BUILD green on its lane, tests present and passing.
- `required_capabilities.json` manifesting the lane's capability ring.
- `evidence.bindings` against the algorithm's `.warrant` spec, with
  generated evidence checked in and the generator named as oracle.
- README + CHANGELOG current.

## Gap survey (2026-12-13, 121 packages)

- `evidence.bindings`: missing in 118 of 121. Only
  rust/hash-functions, rust/sha1, rust/sha256 have them.
- Algorithm warrant specs: sha256, sha1, hash-functions exist.
  MISSING: sha512, blake2b, hmac, md5.
- `required_capabilities.json`: missing in ~38 packages — all of c
  (7) and cpp (7), haskell (7), dart md5/sha1/sha256, java md5/sha1/
  sha256, kotlin md5/sha1/sha256, perl md5/sha1/sha512, elixir
  sha512, python hash-functions, typescript sha512, rust sha256-c
  and sha256-native-jni.
- CHANGELOG: missing in dart blake2b, hmac, sha384.
- Tests: present in every package once lane layouts are accounted
  for (`tests/`, `test/`, `*_test.go`, cabal test suites).

## Slice plan

Execution slices stay one-algorithm, bounded PRs, staggered like
everything else. Docs/data slices (warrant specs) are stagger-exempt.

- S0 (this doc): roadmap PR, docs-only.
- S1: the 4 missing warrant specs (sha512, blake2b, hmac, md5),
  modeled on sha256.warrant's WX-F driver/export shape. Docs-only.
- S2: sha256 lanes first — every CAS lane and MERKLE00's test
  oracle depend on sha256. evidence.bindings + generated evidence
  + capabilities backfill, per lane or per small lane group.
- S3: sha512, then blake2b, then hmac, then sha1, then md5.
  sha1/md5 go last: legacy algorithms, weakest dependents.
- S4: hash-functions umbrella lanes (already have the warrant
  spec; bindings per lane) and the 3 dart CHANGELOGs (fold into
  their algorithm slices, not their own PR).

## Non-goals

- No reimplementation of any hash: vectors already pass; this
  program adds proof, not code.
- No native/JNI lanes get bindings until the generator supports
  their calling convention; spec conformance via vectors suffices
  there, recorded per lane in its slice PR.
- hash-map/hash-set are data structures, not hashes; they ride a
  different program.
