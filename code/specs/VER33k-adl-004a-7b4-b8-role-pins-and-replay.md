# VER33k — ADL-004a.7b.4: B8 role pins and local replay

**Status: reviewed bounded candidate specification.** This slice defines an opt-in conformance
test for role-qualified pins of the private B8 candidate and a real replay through `pif-check`.
It does not authorize release admission, a signature, or a production trust/configuration change.
It does not complete ADL-004a, G-M1, G4, or the B8 publication gate in VER33i. Publishing
the replay/source implementation requires the exact B8 prefix on `main` and fresh checks; local
preparation remains scoped to the accepted private candidate.

## 1. Fixed B8 input snapshot

The input is the exact eight-file B8 sequence from VER33 §5.2 and VER33i, with the physical
roles below. Hashes are SHA-256 of the committed raw PIF bytes, including their LF endings.
This identity is candidate evidence for this test, not an assertion that the files have been
admitted or signed.

| Index | Role | Member | SHA-256 |
|---:|---|---|---|
| 0 | `prelude` | `prelude.pif` | `f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2` |
| 1 | `adl` | `adl-core.pif` | `e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd` |
| 2 | `adl` | `adl-nat.pif` | `f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520` |
| 3 | `adl` | `adl-int.pif` | `683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac` |
| 4 | `adl` | `adl-int-additive.pif` | `2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee` |
| 5 | `adl` | `adl-int-multiplicative.pif` | `0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0` |
| 6 | `adl` | `adl-order.pif` | `1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180` |
| 7 | `adl` | `adl-core-support.pif` | `47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436` |

These identify the eight raw PIF files in the accepted private B8 candidate snapshot at the
repository-relative paths under `code/specs/data/pif/`; they do not state that these files are
available on `main`. Each is retained once as raw bytes for hashing, imports, reader input, and
replay; do not substitute a checkout re-read, a producer manifest, or source-derived hashes for
the bytes actually loaded. The corresponding base environment fold from VER32 §8.3 is
`08d9a8cc6fb746ac3fcb74e6ccd71ec3c77736edada489453c69af781083c7c4`.

## 2. Candidate allow-list set

The opt-in test constructs this `pif-allow 1` text from the fixed rows, in E8 order, with one
final LF:

```text
pif-allow 1
prelude sha256:f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2
adl sha256:e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd
adl sha256:f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520
adl sha256:683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac
adl sha256:2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee
adl sha256:0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0
adl sha256:1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180
adl sha256:47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436
```

This list denotes a **set of `(role, digest)` pairs**, as `parse_allow` currently returns a
`BTreeSet`. Its row order is not chain order: permuting rows must yield the same set, and a
repeated identical row is deduplicated rather than treated as a new refusal. The E8 chain is
still ordered independently and each PIF file must import every earlier file in that chain.
Role is part of each pair: the same digest listed under a different role does not authorize
the chain entry's actual role. `proof` and `claim` entries are forbidden by VER32 §3.9 and the
current parser; neither appears in this candidate set. In the replay test, derive the expected
eight pairs independently from the first eight actual loaded files' `role` and `digest`, then
compare that set with the result of parsing the literal candidate text. Do not derive both
expected and actual sets from the candidate rows themselves.

## 3. Candidate rules-file base section

For a byte-level fixture comparison only, construct the following `pif-rules 2` base section
in E8 order:

```text
pif-rules 2
base prelude sha256:f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2
base adl sha256:e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd
base adl sha256:f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520
base adl sha256:683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac
base adl sha256:2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee
base adl sha256:0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0
base adl sha256:1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180
base adl sha256:47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436
```

This is only the candidate base subsection for comparison. It is **not a complete release
rules policy**: no lemma catalogue is invented here, and this slice does not define or invoke
a rules parser, execution semantics, default authority, sign-off, or admission decision. The
test derives the eight `base <role> <digest>` lines from the first eight actual loaded files,
formats them in their observed E8 order, prefixes the `pif-rules 2` header, and compares the
result byte-for-byte with the literal above. It must not report that the strict diagnostic
executed these rows. VER32 §3.9 remains normative for the complete `pif-rules 2` format and
for any future rules consumer.

## 4. Real B8 replay acceptance

The implementation-ready test reuses the existing Bool reflection producer and the local
Claim convention from VER33j, without committing either generated file. It regenerates the
unsigned `AdlProof.Bool.beq_spec_both` ProofSide file over all eight B8 files, then
`Adl.Bool.beq_spec` / `adl.bool.beq_spec` Claim over all eight files plus that proof file. It
independently constructs the canonical public goal and digest; producer hints are not the
expected-goals source. It builds the ten-entry role sequence:

```text
prelude, adl, adl, adl, adl, adl, adl, adl, proof, claim
```

The test calls `parse_allow` on the candidate allow-list and passes the returned set through
`LoadOptions { allow: Some(&allow), .. }` to the real `load_chain`. First load the regenerated
ten-entry fixture chain once without an allow set solely to inspect the accepted file metadata;
derive the expected eight B8 `(role, digest)` pairs from those first eight loaded entries and
compare them with the independently parsed candidate. Then replay the same chain with the
candidate set in `allow`. It requires all ten files to load, the eight B8 entries to match
their role-qualified allow pairs, and the proof and Claim suffix to remain unsigned and
unallow-listed. It then checks the actual loaded goal
against the independent full display CTE, the canonical binding CTE and digest, empty
transitive axiom footprints, the B8 base fold above, singleton goal aggregate
`6e5f51583d6b2871f7fd68f0e47446c8d803bd3dcdfad1882b30ce54a6411727`, and full ten-file fold
`114492b6c9db7c32ac4c83498e984b2c620ff43b5cdb2d2823d3195010d1a0d6`. Proof and Claim bytes
are regenerated in memory and verified by their existing local tests; this is not a new
stable fixture or admitted release chain.

Required controls:

1. Permute allow-list rows and confirm the parsed set and replay result are unchanged; add an
   identical row and confirm set deduplication, while preserving the same ordered chain.
2. Keep the actual B8 bytes, chain entries, and resolver unchanged while separately removing
   one required pair, changing one allowed digest, or putting a correct digest under the wrong
   role in the candidate allow text. Parse each altered set and run the same chain through
   `load_chain`; require `NotAllowListed { index, .. }` at the corresponding missing B8 entry.
   This isolates the tuple check from chain import or byte-resolution failures.
3. Attempt `proof` and `claim` allow-list rows and assert the current exact `parse_allow`
   errors: `BadControlFile` for `proof`, `ClaimNotLast` for `claim`. Their presence must not
   be made acceptable by a test fixture or a sign-off.
4. Change one byte in a test-only prelude copy's reported profile label, compute the copy's
   new digest, and use that digest in a single-entry prelude chain while retaining the original
   candidate pin set. Require `NotAllowListed` at index 0 before reader or dependent-import
   checks matter. Never alter the committed member or its pinned digest.
5. Construct a separate literal expected rules string, including the `pif-rules 2` header and
   terminal LF. Independently format the first eight observed `Loaded.files` entries as base
   rows in their actual E8 order and compare the complete bytes with that literal. Do not
   build both sides from the same row source, or treat this fixture comparison as parsing,
   executing, or approving rules.
6. Swap two same-role `adl` entries in the actual chain while leaving the eight-pair allow
   set unchanged. Both tuples remain authorized, so require reader `ImportMismatch` at the
   now-misordered PIF entry. Permuting allow-list rows must never reorder or normalize the
   chain.
7. Append an empty test-only `model` file after B8. With the original eight-pair allow set,
   require `NotAllowListed` at the model entry. Then add only that model's
   `(model, digest)` pair to a separate test-local set: the old B8-only proof must now reach
   the reader and fail `ImportMismatch` because it omits the model import. Finally use a
   test-only proof file whose sole change is that exact model import (the existing theorem
   records are retained); it must load before the original B8-only Claim fails
   `ImportMismatch` at the Claim entry. These cases isolate role authorization from stale
   imports. They do not prove a Warrant model, create longer-prefix release evidence, or
   approve any model pin. The original eight candidate pin rows and B8 rules bytes remain
   unchanged. The added model pair exists only in these longer-chain test-local allow sets;
   it is not added to or implied by the fixed eight-row candidate list.

The pair and Claim remain a local singleton proof over B8. A future Warrant model or axioms
appended after B8 form a different, longer base: proof files, Claim, expected goal set, base
fold, and aggregate must all be regenerated for that exact ordered prefix. The original
short-prefix evidence cannot be replayed as evidence for the longer base.

## 5. Trust and dependency boundary

`pif-allow 1` plus `load_chain(allow = Some(...))` demonstrates the existing role-qualified
base check for this candidate test. It does not create an allow-list entry in a governed
release, a `pif-signoff 1`, a signature, an owner decision, an accepted policy, or an
authorization. The candidate `pif-rules 2` base section is not consumed by the current
diagnostic path and does not add that capability.

This work establishes no new semantic rule and changes no VER32 or VER33 digest contract. It
does not satisfy universal or helper lemmas beyond the local Bool target, close G4, complete
the full-model proof, or claim G-M1/ADL-004a/ADL-003a completion. The artifact remains governed
by the single B8 companion and its all-or-nothing acceptance in VER33i §4.

**Sources:** VER33 §§5.2, 5.10, VER33i §4, VER33j; VER32 §§3.7, 3.9, 5.3, 8.3; current
`pif-check::control::parse_allow` and `chain::load_chain` behavior.
