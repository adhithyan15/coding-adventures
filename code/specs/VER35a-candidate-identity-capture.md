# VER35a — Candidate identity capture

**Parent:** [VER35](VER35-capability-safe-release-pilot.md) §5.
**Work item:** [#21171](https://github.com/adhithyan15/coding-adventures/issues/21171),
the first bounded increment of #21161.

## 1. Boundary

Capture byte identities before adding eligibility or signing. The internal
`code/scripts/ver35_candidate.py` tool neither builds nor publishes. It hashes
explicit, finalized inputs from trusted immutable staging and emits portable
data. Its check command recaptures those same expected inputs and requires
exact canonical record bytes. No package code, archive member, hook, network
client or signature provider runs.

A digest identifies bytes. This record does not establish that a report is
honest, the source produced the artifact, a runtime run covered that source,
the analyzer is sound, or the candidate is eligible/approved. Source revision
and package metadata are expected identities supplied by the trusted caller,
not facts derived from report contents. A malicious caller can capture
malicious inputs; the later trusted validation driver must independently check
them before approval is available. No publication workflow consumes this
increment as authorization, and existing VER31 gates remain intact.

## 2. Versioned record

The schema identifier is `ver35-candidate-identity-v1`. Fields are exactly:

| Field | Meaning |
|---|---|
| `schema` | The identifier above |
| `package` | Exactly `rust/wasm-leb128` in this pilot |
| `version` | A canonical SemVer string, at most 128 ASCII characters |
| `registry` | Exactly `https://crates.io` in this pilot |
| `source_revision` | A full lowercase 40-hex Git commit identity |
| `artifact` | `{ "length": integer, "sha256": lowercase 64-hex }` |
| `declaration` | The same identity of the capability declaration bytes |
| `evidence` | Named byte identities; reports are opaque here |
| `policy` | Named byte identities of the selected policy/checker inputs |

No pass/ready/eligible/approved field, timestamp, local path, absolute filename,
signature, credential, derived tier or arbitrary extension is accepted. Keep
behavior and capability reports separately named; their later verifiers own
their interpretation. Input names match `[a-z][a-z0-9_-]{0,63}`. Evidence has
1–32 entries; policy has 1–16. Repeated names are errors, never last-wins.
Two different names may identify equal bytes; this alone proves no coverage.

Canonical SemVer uses three numeric components without leading zeroes;
optional dot-separated prerelease identifiers contain ASCII alphanumerics and
hyphens, with no leading zeroes for numeric prerelease identifiers. Build
identifiers use the same characters and allow numeric leading zeroes.

Canonical encoding is JSON with lexicographically sorted object keys, no
insignificant spaces, ASCII escaping (`ensure_ascii=True`), and exactly one
trailing LF. Integers use decimal digits. All emitted strings are restricted
ASCII. Arrays, floats, booleans and null are absent. Verification compares
the recaptured canonical bytes directly, so duplicate/unknown fields,
alternate whitespace, reordered keys, alternate number spellings, BOMs and
extra data cannot be accepted through permissive JSON parsing.

## 3. Host reader and resource bounds

Host capture/check support is Linux with descriptor-relative no-follow/O_PATH
opens and trusted current-process procfs, strengthened by VER35cu. Unsupported
platforms/safe-open facilities fail explicitly. The record
format itself has no OS paths and can be implemented by qualified local or
mobile clients later; no signature backend is selected here.

Use an absolute descriptor walk from `/`, refusing `..`, symlink ancestors,
symlink leaves and special files. Pin leaves with O_PATH and require regular
files with one link before any readable open. Read-open only that exact pinned
inode through a held trusted current-process procfs FD directory, compare full
pin/read stamps, and check descriptor metadata before/after reading. Nonblocking
readable opens alone cannot prevent device open handlers before type refusal.
Never write any input. Use bounded streamed hashing, not whole-artifact reads.
Reject an observed inode/size/modification change. These checks do not create
an atomic multi-file snapshot or defend against an adversary controlling the
trusted staging process. The caller must seal/own the input snapshot; later
publication rechecks the exact approved bytes rather than trusting paths.

Limits: artifact 64 MiB, declaration 1 MiB, each evidence/policy input 8 MiB,
all captured input bytes together 128 MiB, record 128 KiB. Empty files are
identifiable, not semantically valid evidence. A later verifier must refuse
missing coverage, malformed declarations/reports and unsupported semantics.
Error text uses fixed role names, never input contents or credentials.

## 4. Commands and acceptance

`capture` emits the canonical record on stdout. `check --record PATH` compares
it with identities recaptured using the same required metadata/input options.
Both accept `--package`, `--version`, `--registry`, `--source-revision`,
`--artifact`, `--declaration`, repeated `--evidence NAME=PATH`, and repeated
`--policy NAME=PATH`. A successful check means **identity match**, not release
qualification. No output-file writer, signature or registry subcommand exists.

Test deterministic bytes independent of local paths and argument order;
recapture/check success; changes to every identity class; duplicate and unsafe
names; unsupported package/registry; malformed revisions/SemVer; unknown or
duplicate record fields, noncanonical bytes; missing, linked, special,
oversized or changing inputs; aggregate bounds; unsupported safe opens; and
the absence of authorization fields. Register tests through the existing
portfolio-check shards, without editing the shared CI workflow.

Subsequent #21161 work must validate exact source/export/closure correspondence,
independent analyzer/runtime/Warrant evidence, trusted producer identity,
required control coverage and remaining gaps. #21163 then signs a separately
versioned approval record over qualified identities under current trust policy.
