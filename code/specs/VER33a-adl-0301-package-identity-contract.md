# VER33a / ADL-030.1 — A3-source package identity contract

**Status:** Partial design, specification only. This shard defines the package-identity
boundary for ADL-030. It does not complete VER33a, implement the grammar interpreter, or
establish an A3-source claim.

**Parent:** [VER33](VER33-warrant-algorithm-definition-language.md) §§8.1, 8.3, finding 31,
and S2-1; [VER33b](VER33b-warrant-wir-abi-and-refinement.md) §§1, 5–6, 10–11. The WIR ABI
specification deliberately leaves source identity to this follow-up.

**Related source contracts:** [VER25a](VER25a-rust-subset-grammar.md),
[VER25b](VER25b-rust-to-wir-frontend.md), [VER04a](VER04a-warrant-source-admission.md),
[VER04b](VER04b-warrant-layout-capture.md), and [VER11a](VER11a-lean4-proof-kernel.md)
§§14.3–14.4.

## 1. Scope and terms

An A3-source statement must identify the package that was actually selected for release,
the exact source members interpreted for the claim, the complete exports selected in each
supported build profile, and the interpretation/toolchain context. A digest of one function
or source string does not identify that package.

This contract uses two acyclic identities:

* **Artifact snapshot `A`** is derived from one independently selected release artifact
  through one immutable acquisition. It binds the artifact kind and exact distributed
  envelope when there is one, plus the complete canonical member inventory and bytes.
* **Package subject `S`** is derived from `A` plus the lane and subset versions, the
  externally governed supported-profile set, reviewed toolchain/target/grammar/semantics
  references, and the complete per-profile member-disposition and export maps.

`A` contains no pointer, manifest digest, or other field that points back to `S`. An
embedded package manifest is an ordinary member of `A`; it cannot attest to its enclosing
artifact. `S` is a subject identity used by a future kernel goal. It is not a new
certificate id, signature workflow, release authorization, or substitute for VER31/VER32
chain rules.

The external release selector that decides which artifact is expected is a separate input
to a future verifier. It must not be obtained from the package being checked. If no
independent release selection is available, the verifier may report a **candidate** `A` and
`S` for review, but must not call them the identity of a shipped release or create an
A3-source goal from them.

This slice does not implement artifact acquisition, a package resolver, source parsing,
WIR lifting, kernel interpretation, or evidence authorization. ADL-030/031/032 and each
lane's grammar, semantics, and toolchain work remain open. PIF-009, K1, KRN-016, and KRN-019
remain prerequisites where applicable.

## 2. One immutable artifact root

The verifier first selects the artifact through the independent release input, then obtains
one immutable snapshot. Every later view used for the package claim must be derived from
that same snapshot and retained exact bytes: member inventory, source parsing, module and
export resolution, profile selection, build metadata, and source terms. A later read from a
workspace, checkout, build directory, package cache, or path with the same name is not an
input to that claim.

The acquisition must preserve a stable snapshot for the whole derivation. If the source
cannot be retained or proven immutable across these reads, refuse. Hashing the same live
checkout twice, trusting its embedded manifest, or comparing a source hash against a
different tree does not establish correspondence with the selected artifact. A digest
binds bytes; the later grammar/semantics check establishes what those bytes mean.

`artifact-kind` is part of `A` and distinguishes at least these cases:

| Kind | `A` binds | Claim boundary |
|---|---|---|
| Source directory snapshot | The complete enumerated member tree | Identifies that source tree only; it does not claim a distribution archive or installed container. |
| Source archive | SHA-256 of the exact distributed envelope **and** the canonical member tree decoded from that exact envelope | Both identities must agree with one-to-one decoding. Unsupported archive formats or semantics refuse. |
| Binary/container artifact | Exact shipped output bytes and any separately specified container envelope | This source-equivalence slice does not infer compilation correctness. A binary link needs the actual output pin, same-root build-input/provenance link, and a reviewed compiler-correctness assumption or proof; absent those, refuse binary equivalence. |

A source-directory digest must never be described as a binary, archive, or installed-package
digest. A toolchain version or digest alone does not prove that a native binary was compiled
correctly.

Archive processing must not use host extraction that can overwrite or redirect files. It
must validate the full entry set and path policy before materializing any member. An
archive adapter must account for every entry and the exact envelope bytes; if its format,
metadata, compression behavior, or entry semantics are not specified and checked, refuse.
There is no general archive format admitted by this shard merely because an implementation
can unpack it.

## 3. Canonical member inventory

The member catalog is the exact set of members in `A`, not a selected subset and not a glob
expansion. The catalog and enumerated artifact must be a bijection: no missing, extra,
duplicate, ignored, or silently generated member. This includes package manifests,
lockfiles, `.pif`, `.sig`, configuration, generated files, and non-source assets whenever
they are present in the selected artifact. Extensions never grant an omission rule.

For the first cross-platform contract, use a deliberately narrow canonical path domain:

* A path is relative to the artifact root, uses `/` as its only separator, and has one or
  more nonempty ASCII components drawn from letters, digits, `.`, `_`, and `-`.
* Reject leading `/`, drive or UNC forms, backslashes, NUL/control bytes, empty components,
  components exactly `.` or `..`, and any spelling that requires normalization.
* Reject duplicate paths, file/directory prefix conflicts, case-fold collisions, and
  aliases under any supported target's path rules **before** extraction or source loading.
  The initial ASCII domain avoids inventing Unicode normalization and case rules; packages
  outside it are unavailable until a later path contract admits them.

Regular-file bytes are retained exactly, including line endings, BOMs, comments, and other
trivia. A source-byte to parser-text conversion must be strict and reversible; lossy UTF-8
decoding, newline rewriting, or token-value reconstruction cannot provide the source term
for this identity. VER04a/b origin rules apply when a lane's parser uses normalized views.

The first source-package profile accepts regular files and explicitly represented directory
entries only. Refuse symlinks, hard links, special files, sparse entries, and any archive or
filesystem metadata that can affect compilation, loading, path resolution, permissions, or
runtime behavior unless that metadata has an exact field in the reviewed identity. If an
executable bit can affect an admitted build or load rule, bind it in the member record;
otherwise refuse a member whose mode has that effect. Directory entries may be structural
only when the semantics has no observable dependence on their metadata or emptiness; if an
empty directory or other metadata can affect build discovery, it must be bound explicitly or
the package is refused. There is no implicit empty-directory or mode-bit equivalence.

Every member receives a disposition for every supported profile. At minimum the future
framework must distinguish parsed source members from non-source data members. Non-source
bytes remain part of `A`; if source semantics, a macro, an include, a generator, a loader, or
a runtime path can observe them, they must be modeled as exact inputs or the profile is
refused. Unclassified bytes are never skipped.

## 4. Non-circular distribution and generated members

Evidence selecting or attesting to `A` is detached from the payload in this initial
contract. Do not omit `*.pif`, `.sig`, a package manifest, or any other extension from the
member set to break a digest cycle. If such a file is physically shipped inside the
artifact, it is an ordinary raw member and cannot self-attest to the enclosing envelope.

A future co-shipped evidence carrier would need its own versioned, closed partition format
that exposes one immutably bounded payload and fixed inert evidence slots. It would have to
reject extra, duplicate, aliased, shadowed, or mutable slots and prove that payload code,
module resolution, loaders, build scripts, and search paths cannot read or execute them.
This shard does not admit that partition. For a loose directory without such a specified
carrier, evidence must be detached or the identity is refused. If evidence is detached, it
references the already finalized `A`; it does not claim that an inner payload digest proves
the bytes of an outer package after assembly.

Generated source is identified by its actual shipped member bytes. A recipe, generator id,
or hash of expected output does not select the bytes that were shipped. CI regenerate-and-
diff checks remain staleness checks, not artifact identity or source-equivalence evidence.
Any generator, build script, network fetch, environment variable, registry resolution, FFI,
include, or configuration input that can affect a selected member must be bound as an
admitted profile/build input and interpreted, or refused. In this slice, unsupported dynamic
inputs are refused.

## 5. Package subject and canonical digest framing

The subject is derived in one direction:

```text
A := snapshot(selected-release-artifact)
S := subject(A, lane/subset versions, supported profiles,
             reviewed toolchain/target/grammar/semantics references,
             per-profile member dispositions and export maps)
```

Every record has a versioned, domain-separated encoding. Use SHA-256 with distinct literal
ASCII domains ending in NUL, at least:

```text
warrant.adl.source.member/v1\0
warrant.adl.source.tree/v1\0
warrant.adl.source.profile/v1\0
warrant.adl.source.exports/v1\0
warrant.adl.source.subject/v1\0
```

Every variable-length byte field is preceded by its length as an unsigned 64-bit
big-endian byte count. Every collection is preceded by an unsigned 64-bit big-endian item
count. Fixed-size SHA-256 digests are encoded as their 32 raw bytes, never as variable-case
hex text. Member records use a fixed field order and typed tags for canonical path, kind,
mode/metadata, and exact member bytes. A member digest binds its path and complete content.
The tree record binds the item count and member digests ordered by unsigned bytewise
canonical path. The artifact-kind and envelope-presence tag distinguish a directory tree
from an archive whose exact envelope digest is also bound.

The profile, disposition, and export tables use the same framed-record rule with fixed
field order and explicit collection counts. Maps and sets are ordered by unsigned bytewise
canonical key and reject duplicate keys. Values that are semantically sequences—compiler
arguments, resolver conditions, search paths, include order, or other ordered build
inputs—retain their actual order; they are not sorted to obtain a digest. Unsupported or
ambiguous inputs refuse rather than being normalized into an identity.

The subject record binds `A`'s artifact kind, optional exact envelope digest and tree
digest, the versioned lane/subset identities, the complete required profile set, reviewed
toolchain/target/grammar/semantics identities, and canonical profile tables. Profile ids
are not just display labels: each profile binds its structured target, flags, features,
dependency pins, resolver/build selections, and immutable toolchain identity. Every
dependency must resolve to an exact immutable artifact in the bound input set; unresolved
or unbound dependencies refuse. A free-form version string or producer header is not
enough. Text fields use the exact UTF-8 bytes
required by their field grammar; digests use raw bytes. Reject integer overflow, duplicate
keys, invalid field encodings, missing fields, trailing bytes, and any alternate spelling.

These source identities are inputs to a future ADL source goal. They do not change existing
VER32 or VER33b digest rules, and are not a new certificate identifier.

## 6. Profiles, member selection, and exports

The required supported-profile set is supplied independently by the consuming policy. It
must be nonempty and is exact: the request cannot prune profiles, and the verifier cannot
silently replace an unsupported profile with another. Every required profile must have a
complete disposition table, a complete export map, and a reviewed interpretation; missing
or extra profile records refuse the package claim. If a profile selects a different source
member or package configuration, that selected input is still a member of the same `A`,
with the selection and its meaning bound in the profile record.

The per-profile export map is the complete resolved public surface, not an untrusted
producer's list. It binds each externally visible export name and visibility to its resolved
owning member, exact source declaration identity/span, and actual ordered source signature.
It accounts for module boundaries, aliases, re-exports, rebinding, and conditional export
precedence. Multiple public names may map to the same source declaration only as explicit
map entries. Ambiguous, duplicate, unexpected, profile-dependent-but-unmodeled, or
unresolved exports refuse. The source signature comes from the checked source semantics;
the binding or producer cannot choose a narrower type.

For a WIR-targeted obligation, the export must also resolve through the checked map to the
exact program value and an in-range `FnId` in `Program.functions`, with its actual ordered
parameter and result types, as VER33b requires. A declaration name alone does not select a
WIR function. A separately specified direct pure lift has no WIR `FnId` requirement. Any
producer-supplied export map is only a hint to compare with the verifier-derived map.

## 7. Whole-unit accounting and opaque declarations

Every source member selected for interpretation is parsed to end-of-file by the reviewed
lane grammar. The source-term representation must cover the whole unit: recognized items,
explicitly admissible opaque declarations, and grammar-recognized trivia have exact,
nonoverlapping source origins. Trailing bytes, a parser that stops after the selected
function, overlapping spans, or unexplained syntax refuse.

Opaque status applies only to an individual parsed declaration whose exact byte range is
inside an accounted source member. It is admissible only when checked name resolution is
closed and the declaration cannot affect a lifted export or its transitive meaning in any
supported profile. It must have no macro/configuration rebinding, export or module
resolution effect, load-time effect, or other influence on the selected semantics. A
`macro_rules!`, `use`, `#[cfg]`, C `#define`, package export declaration, build script, or
top-level initializer is not opaque merely because the lifter does not consume it; each
must be modeled under the lane contract or refused.

Opaque items do not excuse an unaccounted file, a non-source member, or a missing build
input. There is no `skip unrecognized` rule and no blanket opaque file. If resolution or
noninterference cannot be proved for every required profile, refuse. This preserves VER33
§8.1's whole-unit and package-level export requirements; the rule is A3-source only and
does not change A3-WIR.

## 8. Handoff to the shared kernel interpreter

Once `A` and `S` are selected, a future ADL-031/032 checker receives actual source-member
terms by value from this same snapshot, along with the exact reviewed grammar-data,
semantics, subset, and interpreter references they require. Hashes identify those inputs but
do not replace the terms or establish their semantics. A source hash substituted for a
source term, or an interpreter that reopens a path outside `A`, is refused.

The parser boundary is one shared kernel-defined grammar interpreter, reviewed once, with
each lane's versioned tokens/grammar supplied as data. There are not eighteen separately
hand-written kernel parsers. The interpreter checks the complete member through EOF; lane
semantics and subset data determine which parsed terms are meaningful and admissible. This
shard sets that input-identity boundary only; it does not implement the interpreter, choose
all grammar productions, or define a completed per-lane subset. VER11a §14.3's source term
by value and kernel-reduction goal are the intended direction, with performance and
termination work left to the later kernel/lane specs.

## 9. Refusal protocol and minimum negatives

The verifier returns no package subject usable for A3-source when any required input is
missing, ambiguous, unsupported, or exceeds a configured bound. A refusal preserves the
existing A0/A1/A2 or WIR-level status; it is not evidence of source equivalence.

| Input or mutation | Required outcome |
|---|---|
| No independent release selector | Candidate `A`/`S` at most; no shipped-artifact identity and no A3-source goal. |
| Same source body but changed, missing, extra, or substituted manifest/member | Different `A`/`S` or refusal; never accept the old export map by path/name alone. |
| Duplicate, case-fold alias, traversal spelling, file/directory conflict, symlink, or unsupported archive entry | Refuse before extraction or source loading. |
| Same source tree in a different actual archive envelope | Distinct archive `A`; its envelope digest and decoded member tree are both checked. |
| Empty, missing, extra, or request-pruned supported profiles | Refuse. |
| Profile flag or target selects a different source file/export without a bound profile record | Refuse; do not reuse another profile's map. |
| Missing generated include, altered generated output, or unbound generator/build script | Refuse; a recipe or CI re-render hash is not the shipped source bytes. |
| Producer export hint differs from actual re-export, alias, signature, or visibility | Refuse the mismatch; use only the checked, complete export map. |
| Macro, cfg, module rebinding, load-time initializer, or false opaque noninterference | Refuse the affected profile/package. |
| Whole source file not parsed through EOF, overlapping item spans, or unexplained source bytes | Refuse; no function-only lift. |
| Lossy text decoding or source hash provided in place of actual source term | Refuse. |
| Unsupported toolchain, ambient environment, network/dependency resolution, or exhausted bound | Refuse; do not infer a default profile or continue with partial inputs. |
| Binary output with no same-root provenance and compiler-correctness basis | No binary source-equivalence claim. |

These cases are the minimum negative corpus for implementation. Positive corpus and
differential requirements belong to ADL-031 and the per-lane lifter rows.

## 10. Explicitly open work

ADL-030.1 fixes the artifact/package identity direction and its refusal boundary only. The
following remain open: an acquisition/release-selection protocol, a supported archive
adapter, the complete package catalog schema, exact profile and toolchain registries,
source-term wire representation, the shared grammar interpreter and grammar-data format,
per-lane subset/semantics, resource quotas, exporter correctness, source-to-WIR or direct
lift proofs, differential evidence, and the evidence needed to make a release authorization.
No implementation or signature is authorized by this document, and ADL-030, ADL-031,
ADL-032, ADL-033, ADL-035, A3-source, G-M2, and G-M4 remain open.
