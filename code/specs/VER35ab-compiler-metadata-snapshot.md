# VER35ab — Caller-pinned compiler development metadata snapshot

Work item #21232, prerequisite to VER35aa/#21231. This increment snapshots
opaque compiler metadata only. It does not build/run a driver, authenticate
compiler inputs, prove dependencies minimal/complete, or interpret semantics.

Use exactly the234 metadata basenames inspected in the official matching
Rust1.100.0/x86_64 development component dated2026-11-12. Preserve distinct
same-crate version/hash filenames; the inspected set has232 distinct crate
stems. Freeze the complete filename set in a reviewed profile. No directory
glob, arbitrary extra library, shared/static/proc-macro payload, bundled script
or source tree is admitted. A future compiler/version/closure change requires
a separately reviewed profile. This is a conservative distribution metadata
set, not a demonstrated minimal linking closure.

Accept caller-trusted pins as bounded strict JSON with exactly schema
ver35-compiler-metadata-pins-v1, rust_version1.100.0, compiler_commit
0ef1bc386059596dada8fb65b50425aab2ea637a, target x86_64-unknown-linux-gnu,
artifact_root and metadata. artifact_root is a canonical absolute trusted
directory; metadata maps each exact reviewed basename to only sha256 and
length. Require lowercase64hex digest and positive exact integer byte length.
Reject duplicate/unknown fields, wrong context or filename set, booleans,
floating/exponent/nonfinite values and malformed/oversized/nontext JSON.

Bound pins128KiB, each payload64MiB, aggregate320MiB. Validate all declared
lengths and the aggregate before reading metadata. Read only fixed leaf names
under the trusted root with the existing descriptor-relative no-follow reader,
including ancestors; refuse links/hardlinks/special/changed files. Enforce
actual per-file/remaining-aggregate bounds, hash/length equality and nonempty
bytes. Retain immutable payloads from those reads; never re-open after checking.
Opaque byte identity is the only format premise; do not decode/load native or
Rust metadata on the host. Immutable caller-owned multi-file staging is a TCB
precondition: individual descriptor stamps are not an atomic set snapshot.

Return frozen byte-bearing assets and canonical path-free catalog bytes of
profile, compiler context, exact basename/digest/length records in sorted order.
Moving the host root does not change catalog identity. CLI emits only metadata,
never local paths or raw assets; digest descriptions are not a restorable store.
Snapshot imports no new backend and executes no compiler/Cargo/metadata tool,
component installer, candidate code or produced driver. Reuse VER35q canonical
JSON/pin primitives and the established safe reader without relaxing either.

Keep compiler/source binding not-established and eligibility/capability verdict
not-evaluated, with caller-pinned-prebuilt-metadata trust. An expected compiler
commit string does not verify a compiler binary or metadata source origins.
Authenticity, build/reproduction and pairing with actual compiler/runtime
snapshots remain separate. Existing compiler256-file/768MiB profiles and F13
are unchanged; later driver assembly uses an explicitly reviewed separate
budget and accounts for this full snapshot, fixed source and tool inputs.

Acceptance: fixed inert metadata fixtures for exact set/context/type/JSON/name/
hash/length/aggregate refusals before payload reads; leaf/ancestor/hardlink/
special/changed-reader controls; immutable/path-independent catalog; CLI
refusal/success. Run all VER35/release/registry controls, coverage, lint/docs/
lessons and mandatory independent review. A live snapshot uses private
exclusive copies of only selected official metadata with externally supplied
pins; retain detailed local diagnostic. No registry/account/key operation,
semantic certificate, authorization/pass flag or complete source/TCB claim.
