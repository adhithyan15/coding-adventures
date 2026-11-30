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
* **Package subject `S`** is finalized only after checking the actual source terms and
  deriving the complete per-profile member dispositions and resolved export maps. It binds
  `A`, the externally governed supported-profile set, lane/subset versions, the shared
  interpreter and grammar/subset data identities, lane-semantics identities, toolchains,
  and the checked profile tables.

`A` contains no pointer, manifest digest, or other field that points back to `S`. An
embedded package manifest is an ordinary member of `A`; it cannot attest to its enclosing
artifact. `S` is a subject identity used by a future kernel goal. It is not a new
certificate id, signature workflow, release authorization, or substitute for VER31/VER32
chain rules.

The external release selector and required profile set are independent inputs to a future
verifier. They must not be obtained from the package being checked. If no independent
release selection or required profile policy is available, the verifier may report a
**candidate** `A` for review, but must not call it the identity of a shipped release or
create an A3-source goal from it.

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

`artifact-kind` is part of `A`. This slice admits only a source directory snapshot and a
source archive. A binary/container can be selected as a different artifact, but it is
outside this source identity grammar and cannot receive a source-equivalence claim here.

| Kind | `A` binds | Claim boundary |
|---|---|---|
| Source directory snapshot | The complete enumerated member tree | Identifies that source tree only; it does not claim a distribution archive or installed container. |
| Source archive | SHA-256 of the exact distributed envelope **and** the canonical member tree decoded from that exact envelope | Both identities must agree with one-to-one decoding. Unsupported archive formats or semantics refuse. |
| Binary/container artifact | No encoding is defined by this slice. | Refuse a source-equivalence claim. A future binary link needs the actual output pin, same-root build-input/provenance link, and a reviewed compiler-correctness assumption or proof. |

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
* Reject duplicate paths, file/directory prefix conflicts, case-fold collisions at every
  component prefix, and aliases under any supported target's path rules **before**
  extraction or source loading. Thus `Foo/a` and `foo/b` collide even though the full file
  paths differ. Reject a component ending in `.`, and reject a case-insensitive component
  whose base before the first `.` is `CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`,
  `COM1`–`COM9`, or `LPT1`–`LPT9`. Unknown target-specific aliases refuse.
  The initial ASCII domain avoids inventing Unicode normalization and case rules; packages
  outside it are unavailable until a later path contract admits them.

Regular-file bytes are retained exactly, including line endings, BOMs, comments, and other
trivia. A source-byte to parser-text conversion must be strict and reversible; lossy UTF-8
decoding, newline rewriting, or token-value reconstruction cannot provide the source term
for this identity. VER04a/b origin rules apply when a lane's parser uses normalized views.

The initial member grammar admits regular files only. Directory paths are structural and
are derived as the proper component prefixes of file paths; they are not separately hashed.
Empty directories are refused. An archive may contain explicit directory records only when
each one is an exact derived prefix with no extra metadata; they are checked but do not add
another member. This removes ambiguity between implicit and explicit parent directories.
Refuse symlinks, hard links, special files, sparse entries, and archive/filesystem metadata
that can affect compilation, loading, path resolution, permissions, or runtime behavior.
The member metadata policy byte is `0x00`, meaning the reviewed profile establishes that
permissions have no admitted semantic effect; executable or otherwise behavior-affecting
modes are refused. No mode-bit equivalence is inferred when a mode can affect behavior.

Every file receives a disposition for every supported profile. The only initial
dispositions are parsed source (`0x00`) and non-source data (`0x01`). Non-source bytes remain
part of `A`; if source semantics, a macro, an include, a generator, a loader, or a runtime
path can observe them, they must be modeled as exact inputs or the profile is refused.
Unclassified bytes are never skipped.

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
admitted profile/build input and interpreted, or refused. This slice admits dependencies
only when their exact selected bytes are members of `A`, or when they are independently
reviewed toolchain/grammar/semantics identities. External transitive dependency acquisition
is not defined here and is refused; no cache, registry, workspace, or fallback path may
supply additional source or build inputs.

## 5. Package subject and exact digest framing

The evidence and derivation order is:

```text
A := snapshot(selected-release-artifact)
T := parse and resolve actual member bytes under independently selected profiles
     and reviewed interpreter/grammar/subset/semantics inputs
S := finalize(A, T, complete derived dispositions and exports)
```

`T` is not a producer-supplied digest or map. A producer may offer candidate terms or
exports, but the verifier checks them from retained bytes; it cannot use a candidate `S` to
choose parsing, exports, profiles, or source terms. A WIR program is not an input to source
export derivation. A later checked relation may link `(S, profile, source export)` to an
exact WIR `Program`/`FnId`; multiple valid lifts may correspond to the same source subject.

### 5.1 Primitive encodings and references

All byte strings below are finite byte sequences. `U8(n)` is one byte. `U64(n)` is an
unsigned 64-bit big-endian integer; overflow refuses. `B(x) = U64(len(x)) || x`.
`D32(x)` is exactly 32 raw SHA-256 digest bytes. `Opt32(None) = 0x00`; `Opt32(Some(d)) =
0x01 || D32(d)`. Booleans and tags are one byte, never text. No parser accepts an alternate
encoding, trailing bytes, or a noncanonical integer.

A text identifier is `B(UTF8(s))` under its field-specific grammar, with strict UTF-8,
no normalization, and no NUL. Domain strings below are their exact ASCII bytes followed by
one actual `0x00` byte. Hashing uses SHA-256 over the stated preimage, not over hexadecimal
display text.

The outer identifiers `lane-id`, `lane-version`, `subset-id`, `subset-version`, and
`profile-id` are nonempty lowercase ASCII strings matching `[a-z0-9][a-z0-9._-]*`.
Other text fields are admitted only by a recognized nested schema that specifies their
canonical encoding.

`Ref(schema, content)` is `D32(schema) || D32(content)`. `schema` is SHA-256 of the exact
reviewed, versioned schema bytes. `content` is SHA-256 of the exact referenced artifact
bytes or the canonical record bytes required by that schema. A nested `LaneRecord` is
`D32(schema) || B(body)`; the verifier fully parses the body, recomputes its canonical
encoding, and checks the schema digest. When a reference names a `LaneRecord`, its content
digest is SHA-256 of those canonical body bytes. Unknown schema ids, noncanonical bodies,
or unreviewed content refuse. A bare hash of an opaque producer blob never authorizes a
claim. Nested schemas for lane-specific build settings and export identities remain future
work; until a canonical schema for them is reviewed, that profile/lane is unavailable.

### 5.2 Exact outer hash grammar

The following records are the complete outer grammar for this slice. `||` denotes
concatenation. Tags have exactly the values shown; other values refuse.

```text
member domain      = "warrant.adl.source.member/v1" || 0x00
tree domain         = "warrant.adl.source.tree/v1" || 0x00
artifact domain     = "warrant.adl.source.artifact/v1" || 0x00
disposition domain  = "warrant.adl.source.disposition/v1" || 0x00
exports domain      = "warrant.adl.source.exports/v1" || 0x00
profile domain      = "warrant.adl.source.profile/v1" || 0x00
subject domain      = "warrant.adl.source.subject/v1" || 0x00

member preimage = member-domain || 0x01 || B(path) || 0x00 || B(raw-file-bytes)
member digest   = SHA256(member preimage)

tree preimage   = tree-domain || U64(file-count) || D32(member-digest_0) || ...
tree digest     = SHA256(tree preimage)

artifact preimage (directory) = artifact-domain || 0x00 || Opt32(None) || D32(tree)
artifact preimage (archive)   = artifact-domain || 0x01 || Opt32(Some(envelope-sha256)) || D32(tree)
A = SHA256(artifact preimage)

disposition entry = B(path) || U8(disposition)
disposition table preimage = disposition-domain || B(profile-id) || U64(file-count) || entries
disposition digest = SHA256(disposition table preimage)

exports preimage = exports-domain || B(profile-id) || D32(export-schema-id) || B(canonical-export-body)
exports digest = SHA256(exports preimage)

profile preimage = profile-domain || B(profile-id) || Ref(toolchain) ||
                   D32(build-record-schema-id) || B(canonical-build-record) ||
                   D32(disposition-digest) || D32(exports-digest)
profile digest = SHA256(profile preimage)

subject preimage = subject-domain || D32(A) || B(lane-id) || B(lane-version) ||
                   B(subset-id) || B(subset-version) || Ref(shared-interpreter) ||
                   Ref(grammar-data) || Ref(subset-data) || Ref(lane-semantics) ||
                   U64(profile-count) ||
                   (B(profile-id) || D32(profile-digest))_0 || ...
S = SHA256(subject preimage)
```

A file member uses kind tag `0x01`, followed by its canonical path, metadata-policy tag
`0x00`, and exact raw bytes as shown. Policy `0x00` means the reviewed profile proves that
permissions have no admitted semantic effect; behavior-affecting modes refuse. The initial
contract does not hash directories as members: directory paths are structural and derived
from file path prefixes. Empty directories refuse. Explicit archive directory entries are
accepted only for exactly those derived prefixes, with empty content and no extra metadata;
they are validated but not separately hashed. The root directory is implicit.

Files in the tree are ordered by unsigned lexicographic comparison of their complete
canonical path bytes. The path set is checked before hashing for duplicates and component-
prefix collisions under ASCII lowercase folding; every implicit directory prefix has one
canonical spelling. Disposition entries are ordered by path bytes and must name every file
exactly once. Disposition tags are `0x00` parsed source and `0x01` non-source data. Unknown
tags refuse.

The required profile ids are supplied by independent verifier policy, are nonempty, and are
sorted by unsigned UTF-8 byte order. The profile table has exactly that many entries and
each entry begins with its exact id bytes. Profile ids in tables are unique. Semantic
sequences inside reviewed build records retain their order; only schema-defined maps/sets
are sorted by their canonical key bytes. Unknown ordering rules refuse.

Exports are a schema-validated canonical record body. Within a reviewed export schema,
each key must distinguish the full public identity (including namespace, item kind,
overload/signature disambiguator, and conditional binding identity where applicable). Each
entry identifies the owning member path and a zero-based half-open `[start,end)` byte span
within that exact raw member, the resolved source declaration, visibility, and any checked
source signature required for a selected callable. Noncallable exports and aliases are
represented if the reviewed lane schema can resolve them; otherwise refuse. Complete
surface means every public export, not only exports selected for WIR lifting.

For a reviewed nested profile/build schema, the canonical body binds structured target,
flags, features, resolver/build selections, and ordered settings. External dependency
artifacts are refused in this slice; dependencies must be selected exact members of `A`,
except independently reviewed toolchain/grammar/semantics references. A free-form version
label or producer header is not an identity. No unknown profile/build schema is accepted.

### 5.3 Known-answer examples

For a one-file source directory whose canonical path is ASCII `a` and whose raw bytes are a
single NUL byte, the member preimage is the following hex bytes and the digest is fixed:

```text
preimage = 77617272616e742e61646c2e736f757263652e6d656d6265722f7631000100000000000000016100000000000000000100
SHA256   = d1ebbd28fc57da15a6b46de3d029e33c00c88c7d56d2906e53dd5b22b452e148
```

For the one-entry tree containing that member digest:

```text
preimage = 77617272616e742e61646c2e736f757263652e747265652f7631000000000000000001d1ebbd28fc57da15a6b46de3d029e33c00c88c7d56d2906e53dd5b22b452e148
SHA256   = 5e0ebfcac9089ca4ff7b42358bca93c1a15c3f4a6bef710d9114df03ac9b34b1
```

For a directory artifact, `Opt32(None)` is the one byte `00`; with that tree digest the
artifact preimage and digest are:

```text
preimage = 77617272616e742e61646c2e736f757263652e61727469666163742f76310000005e0ebfcac9089ca4ff7b42358bca93c1a15c3f4a6bef710d9114df03ac9b34b1
SHA256   = 682a5bd0f760d216a9940e9df16b1eadd54ced12728265377d571180ece9127b
```

These vectors pin the domain terminator, framing, tags, and raw digest order.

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
precedence. The canonical key distinguishes namespace, item kind, overload/signature, and
conditional binding identity. Entries bind the owning path and zero-based half-open raw-byte
span. Multiple public names may map to the same source declaration only as explicit map
entries. Ambiguous, duplicate, unexpected, profile-dependent-but-unmodeled, or unresolved
exports refuse. The source signature comes from checked source semantics; the binding or
producer cannot choose a narrower type. If a lane cannot enumerate a complete surface or
represent a noncallable export, that lane is unavailable under this slice.

For a WIR-targeted obligation, the export must also resolve through the checked map to the
exact program value and an in-range `FnId` in `Program.functions`, with its actual ordered
parameter and result types, as VER33b requires. A declaration name alone does not select a
WIR function. This relation is checked after `S`, and the WIR program cannot determine the
source export map. A separately specified direct pure lift has no WIR `FnId` requirement.
Any producer-supplied export map is only a hint to compare with the verifier-derived map.
VER33b report v1 accepts only `wir-refinement`; `S` alone is neither a certificate nor a
goal proof. A source report needs a separately reviewed source protocol/version.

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

After the independent selector and profile policy are fixed, a future ADL-031/032 checker
acquires `A`, derives source terms by value from its retained member bytes, and checks them
with the exact shared-interpreter, grammar-data, subset, and lane-semantics references.
It then derives and verifies dispositions and complete exports and only then finalizes `S`.
Hashes identify inputs but do not replace terms or establish semantics. A source hash
substituted for a source term, a producer map used instead of checked resolution, or an
interpreter reopening a path outside `A` is refused. The source subject does not include a
WIR program/FnId relation; that link is a later checked relation and does not alter `S`.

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
| No independent release selector or required-profile policy | Candidate `A` at most; no finalized `S`, shipped-artifact identity, or A3-source goal. |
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

ADL-030.1 fixes the outer artifact and subject hash grammar, but not the acquisition or any
nested lane schema. The following remain open: an acquisition/release-selection protocol,
a supported archive adapter, canonical schemas for profile/build records and complete
exports, exact profile and toolchain registries, source-term wire representation, the shared
grammar interpreter and grammar-data format, per-lane subset/semantics, resource quotas,
exporter correctness, source-to-WIR or direct lift proofs, differential evidence, and the
evidence needed to make a release authorization.
No implementation or signature is authorized by this document, and ADL-030, ADL-031,
ADL-032, ADL-033, ADL-035, A3-source, G-M2, and G-M4 remain open.
