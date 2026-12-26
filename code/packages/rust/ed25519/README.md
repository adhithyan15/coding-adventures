# Ed25519 Digital Signatures (Rust)

A from-scratch implementation of Ed25519 digital signatures (RFC 8032) in Rust,
using radix-2^51 field arithmetic with no external big-integer dependencies.

## What Is Ed25519?

Ed25519 is an elliptic curve digital signature algorithm (EdDSA) operating on the
twisted Edwards curve -x^2 + y^2 = 1 + d*x^2*y^2 over GF(2^255 - 19). It provides
32-byte keys, 64-byte signatures, 128-bit security, and deterministic signing.

## Usage

```rust
use coding_adventures_ed25519::{generate_keypair, sign, verify};

let seed = [0u8; 32]; // Use a CSPRNG in production!
let (public_key, secret_key) = generate_keypair(&seed);
let signature = sign(b"hello, world", &secret_key);
assert!(verify(b"hello, world", &signature, &public_key));
```

`verify` rejects non-canonical and small-order public-key and signature points.
Trust-boundary code can additionally require canonical non-identity keys in the
prime-order subgroup with `is_valid_public_key` before retaining an external key.

## Timing side channels

`generate_keypair` and `sign` handle secrets and are written to take the same
steps whatever the secret is. `verify` and `is_valid_public_key` handle only
public data and may take data-dependent time.

| Weakness | Where it applied | Defence | Evidence | What is not covered |
|----------|------------------|---------|----------|---------------------|
| CWE-208 observable timing discrepancy; CWE-385 covert timing channel | scalar multiplication, reduction and `r + k*a` mod L, field reduction | fixed 4-bit window with a full table scan, fixed-round mod L, mask selects behind `black_box`, fixed inversion chain, `#![forbid(unsafe_code)]` | equivalence tests against the old code; operation-trace test (field operations identical across secrets, with a negative control); source check that field reduction has no branch | `black_box` is best effort, so a new compiler or target needs re-inspection; the trace test does not see the mod L loop, so putting a branch back into it would not be caught by tests; the source check on field reduction sees only branches written there, not ones the compiler emits, a secret-indexed lookup, or a branching library call; assumes constant-time integer multiply; no power or speculative-execution defence; secrets are not wiped; message length is public |

`sign` uses only the seed half of the 64-byte secret key and derives the public
key from it, ignoring the stored copy. Trusting a substituted copy would sign
the same nonce over two challenges and expose the private scalar. This costs one
extra scalar multiplication per signature.

## Dependencies

- `coding_adventures_sha512` — our from-scratch SHA-512 implementation

## How It Fits

This package builds on SHA-512 and provides the signing layer needed for
protocols like SSH and TLS. It sits alongside X25519 (key exchange) in the
Curve25519 family.

## Testing

```sh
cargo test -v
```

All five Ed25519 test vectors of RFC 8032 Section 7.1 are included, plus field
arithmetic, point operation, encoding/decoding, rejection, and constant-time
equivalence, operation-trace and source-check tests.
