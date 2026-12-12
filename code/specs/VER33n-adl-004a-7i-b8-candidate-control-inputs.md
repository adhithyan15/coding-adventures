# VER33n — ADL-004a.7i: physical B8 candidate control inputs

**Status: reviewed bounded candidate-control specification.** This slice materializes the
existing B8 role pins as test-candidate files and exercises the ordinary `pif-check` allow-list
input against the combined 15-file proof chain. It does not create release policy, authenticate
a signer, or admit B8. The separate rules file contains only the ordered B8 base subsection of
`pif-rules 2`; it is not a complete rules policy and is never parsed or executed here.

## 1. Existing control path and boundary

The current `pif-check` implementation has no repository-default PIF allow-list or governed
candidate-admission store. Its ordinary CLI accepts an explicit `--allow <path>`, reads that
file, calls `parse_allow`, and passes the resulting role/digest set to `load_chain`. A success
report may say `base_trust: allow-listed`; that describes this explicit structural check. It
does not authenticate a signature or establish that the file is authorized by a release owner.
The current CLI has a separate control-binding diagnostic that observes raw rules bytes; this
slice does not invoke that diagnostic or treat it as a rules evaluator.

The candidate files below are opt-in conformance inputs. Their B8 digest values identify the
accepted private candidate; they do not state that the B8 PIF members are available on `main`.
They are not installed as a default, configuration, signer allow-list, or release record. They do
not modify the `pif-check` API, `LoadOptions`, parser, roles, VER32 digest semantics, or any B8
PIF bytes. The ordinary reader continues to enforce chain order and exact imports independently
of allow-list row order.

## 2. Physical candidate files

Add exactly these two test-candidate files beneath `code/specs/data/pif/`:

* `adl-b8-candidate.allow`
* `adl-b8-candidate.rules-base`

The first file is the eight `(role, digest)` entries from VER33k §2, in E8 order, with the
header and one final LF:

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

The tuple is role-qualified: one prelude and seven ADL entries. There are no `proof` or
`claim` rows. `parse_allow` returns a set, so its accepted semantics remain invariant under row
permutation and identical-row deduplication; neither operation may reorder the PIF chain.
This physical ordering is a readable representation of the fixed rows, not an assertion that
the parser treats them as a sequence.

The second file is the independently named, deliberately incomplete base subsection. Its
entire content is the exact VER33k §3 candidate, including one final LF:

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

This is not a full `pif-rules 2` file: it has no lemma catalogue and is not accepted here as
an executable policy. The candidate test opens it as bytes and compares it against a separate
literal expected value. It must not pass this partial file to a rules parser or diagnostic,
claim that its base rows were executed, or infer any decision from its contents.

Both files are ASCII with LF endings and exactly one terminal LF. The existing `.gitattributes`
rule `* text=auto eol=lf` applies. The test checks each committed raw byte sequence against
an independently authored literal, checks that there is no CR or BOM, and checks the final
LF. No platform newline conversion may change these candidate inputs.

## 3. Ordinary CLI replay of the common chain

Use the common B8 proof construction and final Claim from VER33l §§2–5. Regenerate its six
ProofSide files and one final Claim in memory over the exact retained eight B8 bytes; write
those bytes and the B8 bytes into a temporary digest store, and write the exact ordered 15-row
`pif-chain 1` file into a temporary path. The roles are `prelude`, seven `adl`, six `proof`,
then one `claim`. Each proof and the Claim imports every prior physical digest. The proof and
Claim suffix stays unsigned and is never allow-listed.

Invoke the existing ordinary file-consuming `pif_check::cli::run` with `--store`, `--chain`,
`--allow`, and an independently constructed full three-line `--goals` list. For `--allow`,
pass the repository path of the committed `adl-b8-candidate.allow` directly; do not parse its
bytes in a helper and pass a separately constructed set in place of the CLI file input. Do not
pass `--signoff`, `--unsafe-no-allow`, `--control-binding-diagnostic`, or `--rules`. This
exercises the same path as a normal CLI caller: physical control-file read, `parse_allow`,
ordinary chain loading, kernel checks, and goal checks.

Require a successful report with `base_trust` equal to `allow-listed`, `allow_list` equal to
`checked`, `goals_list` equal to `checked`, `signoff.provided` equal to `false`, and
`goals_sha256_verified` equal to `false`. Also require the exact B8 base environment
`08d9a8cc6fb746ac3fcb74e6ccd71ec3c77736edada489453c69af781083c7c4`, the full 15-file
environment `3e9a33085edbc2d4980dad7d7daffe3a2a46ecc80768fa5eb813fb947fe1a440`, and the
computed `goals_sha256` aggregate
`2247cd8cbeadb9dfee9788cae878efe4c6e58b0cafa169c19de60618352a4c83`.
The B8 fold and goal aggregate are pinned in VER33l; the full-chain value is the current
accepted common-chain test KAT and is recomputed from the actual 15 retained files. These are
candidate test values, not signed evidence. Independently load the retained 15 bytes and check
roles, digests, full imports, goal IDs/types/digests, and empty transitive footprints; the
ordinary CLI report must agree with that real chain. Reuse the existing common-chain
expected-type and KAT acceptance instead of creating a second producer or new proof semantics.

## 4. Candidate-file acceptance and refusals

1. Compare raw `include_bytes!` contents of both committed paths with independent expected
   literals from this contract. For the allow file, parse the physical text and compare the
   resulting set with `(role, digest)` pairs independently observed from the first eight
   loaded chain entries. For the rules-base file, independently format the first eight
   observed `Loaded.files` entries in E8 order, prefix the header, and compare the resulting
   bytes with the literal file. Do not derive both sides of either comparison from one set of
   rows.
2. The positive replay uses only the committed allow path. For row permutation and duplicate
   deduplication, write each variant to its own temporary allow path and run the same valid
   chain; both must pass as the same set, while the chain order and imports remain unchanged.
3. Keep the valid 15-file chain, content-addressed store, and source bytes fixed while removing
   a required B8 pair, changing its digest, or placing a correct digest under the wrong role.
   Use the temporary mutated allow files with the ordinary checker and require
   `NotAllowListed` at the precise corresponding B8 index. An allow row for `proof` is
   rejected by `parse_allow` as `BadControlFile`; one for `claim` is rejected as
   `ClaimNotLast`.
4. Swap two B8 `adl` members in an otherwise well-shaped test chain without changing the
   eight-row set. Both remain role-authorized; the normal reader must reject the first
   now-wrong import with `ImportMismatch`. This shows that the set cannot reorder E8.
5. In a test-only prelude copy, change exactly the initial `p` of the profile label
   `pif-prelude` to `q` (`profile native "qif-prelude\u{20}0.1"`); preserve every other
   byte. Store the changed member under its newly computed digest. Update only chain entry 0
   to that digest; keep the committed allow path, all later chain entries, and every later
   stored member unchanged. The ordinary CLI must report `NotAllowListed` at index 0 and
   identify the changed member's new digest, before it can reach dependent-import checks.
   Never file changed bytes under their old digest or alter the committed member.
6. Keep the existing `.7b.4` longer-prefix controls: an added model row is a separate,
   test-local authorization case; stale proof or Claim imports are rejected at their actual
   chain positions. The committed eight-row file remains unchanged.
7. Exercise exact Go build-tool routing for the two control paths to `rust/adl-prelude`, whose
   test reads them: each exact path selects that consumer; language filtering, a missing
   consumer, fallback hash inputs, and the Kiln repository-input export are checked. Keep the
   existing exact PIF consumers. Prefix, suffix, backslash, nested `docs/`, `pifx/`, and
   unrelated-control lookalikes select nothing. Register only the two literal paths, with no
   broad directory/glob rule. Run the official source-input boundary check after registration.

The candidate controls do not create `pif-signoff 1`, an authorized principal/key, release
admission, a policy source, or a production default. A caller may supply any explicit allow
file to the current CLI; this candidate merely checks one concrete set against one real chain.
The ordinary report's `allow-listed` label is structural and is not authentication.

## 5. Scope

This physical-input test composes VER33k's B8 role pins with VER33l's common 15-file chain.
It neither expands the B8 manifest nor alters any PIF member. The candidate rules-base file
does not supply a lemma inventory, execute rules, bind a sign-off, or replace the full rules
policy required by VER32 §3.9. No key, signature, owner statement, G4 result, model proof,
ADL-004a or ADL-003a completion, or release admission is implied. Longer bases still require
fresh proof/Claim imports and independently checked goals and folds; this candidate is only
for the exact B8 snapshot.

## 6. Bounded implementation stages

1. **Physical files and routed small consumer:** add only the two fixed control files; add
   their exact paths to the existing `rust/adl-prelude` Go repository-input consumer and its
   positive/lookalike/language/fallback/Kiln-export tests and changelog. In Rust, read the
   actual candidate files, compare raw bytes with independent literals, parse the actual
   allow file, and compare its set with independently observed B8 roles/digests. Compare the
   incomplete rules subsection as bytes only. Run the official sync-boundary check. This
   ensures the first Rust test consumer is selected as soon as the physical files exist.
2. **Full ordinary CLI replay:** add the 15-file CLI replay and the refusal cases in §4.
   This uses the already routed consumer and adds no new external input paths. Do not modify
   PIF producers, `pif-check` production behavior, or B8/common-chain bytes.

The `.7i` acceptance is complete only when both stages pass together. If the Rust consumer
and Go routing do not fit one reviewable slice, freeze stage 1 first and make stage 2 its
explicit dependent child; do not drop either contract or count the candidate file alone as
acceptance. Private preparation may use the accepted private B8 candidate after spec review.
Publishing Stage 1's source/control inputs requires this `.7i` contract and the exact B8
source/artifact on `main`, plus fresh checks that the physical files, Rust consumer, and Go route
are selected and pass; it does not require the common proof/Claim APIs. Publishing Stage 2
additionally requires the common proof/Claim sources on `main` and fresh successful 15-file
ordinary CLI replay/refusal checks. Both stages are required for `.7i` acceptance.

**Sources:** VER32 §§3.7, 3.9, 5.3, 8.3; VER33 §5.2; VER33i §4; VER33k §§1–5; VER33l §§1–5;
`pif-check::control::parse_allow`, `chain::load_chain`, and the ordinary `cli::run` path.
