# Provenance ledger — papers (Turing 1936)

Every claim below resolves verbatim quotes to byte spans in the CAS
source blob. Nothing is cited on trust: run
`python3 code/specs/data/papers/verify_claims.py` to re-check the blob
hash and every span. Source blob `b1ecc7cc245d35ba`:
73,522 bytes, sha256
`b1ecc7cc245d35ba4f76e2ab26956702bff2d653a51cf1b7f58d74155a37adad`.

**Totals — claims grounded: 26 · spans verified: 38 · unverified: 0**

Blob stored at `cas/objects/sha256/b1ecc7cc…37adad` via the Mac CAS
backend (put + readback verified 12-12); the `.txt` remains the
human-readable source.

| claim | section | status | source | spans |
|---|---|---|---|---|
| `t36-computable-def` | 1 | grounded | src:b1ecc7cc245d35ba | [238:314] ✓ |
| `t36-finite-states` | 1 | grounded | src:b1ecc7cc245d35ba | [3179:3219] ✓ |
| `t36-single-move` | 1 | grounded | src:b1ecc7cc245d35ba | [4461:4514] ✓ [4516:4554] ✓ |
| `t36-automatic` | 2 | grounded | src:b1ecc7cc245d35ba | [5668:5726] ✓ [5760:5774] ✓ |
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

## Sections 6-8

| claim | section | status | source | spans |
|---|---|---|---|---|
| `t36-universal-exists` | 6 | grounded | src:b1ecc7cc245d35ba | [22315:22385] ✓ |
| `t36-universal-input` | 6 | grounded | src:b1ecc7cc245d35ba | [22481:22527] ✓ |
| `t36-universal-behavior` | 6 | grounded | src:b1ecc7cc245d35ba | [22592:22632] ✓ |
| `t36-diagonal-fallacy` | 8 | grounded | src:b1ecc7cc245d35ba | [30839:30895] ✓ [30915:30988] ✓ |
| `t36-enumeration-equivalence` | 8 | grounded | src:b1ecc7cc245d35ba | [31064:31132] ✓ [31134:31212] ✓ |
| `t36-no-general-process` | 8 | grounded | src:b1ecc7cc245d35ba | [31283:31352] ✓ |

## Sections 9-11

| claim | section | status | source | spans |
|---|---|---|---|---|
| `t36-no-proof-yet` | 9 | grounded | src:b1ecc7cc245d35ba | [37443:37488] ✓ |
| `t36-intuition-appeal` | 9 | grounded | src:b1ecc7cc245d35ba | [37590:37658] ✓ [37660:37731] ✓ |
| `t36-three-kinds` | 9 | grounded | src:b1ecc7cc245d35ba | [37857:37908] ✓ |
| `t36-computable-function` | 10 | grounded | src:b1ecc7cc245d35ba | [52091:52162] ✓ [52236:52300] ✓ |
| `t36-no-solution` | 11 | grounded | src:b1ecc7cc245d35ba | [60133:60202] ✓ [67601:67626] ✓ |
| `t36-reduction` | 11 | grounded | src:b1ecc7cc245d35ba | [67312:67375] ✓ [67447:67523] ✓ |

## Query the paper in Adj

The [papers dictionary](dictionary.adj) maps claim identifiers to their
wording. The [Turing rulebook](turing-1936.rulebook.adj) links each identifier
to its paper, section and source proof. Adj uses underscores in identifiers.
For example, `t36_circle_free` is the claim `t36-circle-free` above.

Build `adj-lang-cli` and `adj-verify` from the Rust workspace and add them
to your `PATH`. Run the commands from the repository root.

```sh
python3 code/specs/data/papers/render_adj.py --check
adj-lang-cli code/specs/data/papers/turing-1936.query.adj
adj-verify --snapshots code/specs/data/papers/cas/objects/sha256 \
  code/specs/data/papers/turing-1936.query.adj
```

The query enumerates all 26 claims with their sections. The verifier
replays the proofs and checks all 38 pins, including every additional
span required by a multi-span claim. To update the dictionary or rulebook,
edit the claim records under `claims/` and rerun `render_adj.py` without
`--check`. Extend an excerpt with relevant context if its text occurs
more than once in the snapshot.

## Public-domain source pilot

The 1843 Analytical Engine article has its own [source record](cas/sources/b6bc1c60bee0d452.json) and [three page-checked claims](claims/1843-analytical-engine.json). The verifier checks the pilot's explicit span digests and offsets. The totals above describe Turing's paper.
