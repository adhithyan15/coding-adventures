# Provenance ledger — papers (Turing 1936)

Every claim below resolves verbatim quotes to byte spans in the CAS
source blob. Nothing is cited on trust: run
`python3 code/specs/data/papers/verify_claims.py` to re-check the blob
hash and every span. Source blob `b1ecc7cc245d35ba`:
73,522 bytes, sha256
`b1ecc7cc245d35ba4f76e2ab26956702bff2d653a51cf1b7f58d74155a37adad`.

**Totals — claims grounded: 14 · spans verified: 20 · unverified: 0**

Blob stored at `cas/objects/sha256/b1ecc7cc…37adad` via the Mac CAS
backend (put + readback verified 12-12); the `.txt` remains the
human-readable source.

| claim | section | status | source | spans |
|---|---|---|---|---|
| `t36-computable-def` | 1 | grounded | src:b1ecc7cc245d35ba | [287:313] ✓ |
| `t36-finite-states` | 1 | grounded | src:b1ecc7cc245d35ba | [3179:3219] ✓ |
| `t36-single-move` | 1 | grounded | src:b1ecc7cc245d35ba | [4461:4514] ✓ [4516:4554] ✓ |
| `t36-automatic` | 2 | grounded | src:b1ecc7cc245d35ba | [5668:5699] ✓ [5760:5774] ✓ |
| `t36-figures` | 2 | grounded | src:b1ecc7cc245d35ba | [6395:6440] ✓ |
| `t36-circle-free` | 2 | grounded | src:b1ecc7cc245d35ba | [7375:7441] ✓ [7501:7541] ✓ |

## Sections 3-5

| claim | section | status | source | spans |
|---|---|---|---|---|
| `t36-example-machine` | 3 | grounded | src:b1ecc7cc245d35ba | [8231:8273] ✓ |
| `t36-alternate-squares` | 3 | grounded | src:b1ecc7cc245d35ba | [11378:11441] ✓ [11531:11587] ✓ |
| `t36-skeleton` | 4 | grounded | src:b1ecc7cc245d35ba | [12941:12988] ✓ |
| `t36-mfunction` | 4 | grounded | src:b1ecc7cc245d35ba | [13817:13841] ✓ |
| `t36-standard-description` | 5 | grounded | src:b1ecc7cc245d35ba | [20562:20606] ✓ |
| `t36-description-number` | 5 | grounded | src:b1ecc7cc245d35ba | [21002:21042] ✓ |
| `t36-enumerable` | 5 | grounded | src:b1ecc7cc245d35ba | [21311:21367] ✓ [21436:21457] ✓ |
| `t36-satisfactory` | 5 | grounded | src:b1ecc7cc245d35ba | [22068:22113] ✓ [22123:22151] ✓ |

Next: Sections 6-8 claims (universal machine, diagonal argument), then a
papers dictionary plus adj-lang rulebook form once the claim set is wide
enough to need the compiler.
