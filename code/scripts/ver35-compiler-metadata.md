# Compiler development metadata snapshot

ver35_compiler_metadata.py snapshots the closed234-file metadata set from the
matching Rust1.100/x86_64 development component. It reads opaque bytes using
external expected pins and the existing descriptor-safe reader. It never loads
metadata, runs a compiler/installer or executes candidate/driver code.

    python3 -I /trusted/main/code/scripts/ver35_compiler_metadata.py \
      --pins /trusted/policy/compiler-metadata-pins.json
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_compiler_metadata.py

The exact pin keys are schema, rust_version, compiler_commit, target,
artifact_root and metadata. Use schema ver35-compiler-metadata-pins-v1,
rust_version1.100.0, compiler_commit0ef1bc386059596dada8fb65b50425aab2ea637a and
target x86_64-unknown-linux-gnu. The absolute canonical artifact_root contains
only caller-owned immutable inputs; metadata maps every reviewed full basename
to exactly lowercase SHA-256 and positive integer length. The implementation's
FILENAMES set is the fixed profile. Distinct versions of the same crate retain
their separate hashed basenames. Unknown/missing names and path overrides fail.

Bound pins128KiB, individual assets64MiB and aggregate320MiB. Check all declared
lengths before payload reads, then actual bytes/hash/length through no-follow
descriptor walks. Links, hardlinks, special files and observed changes refuse.
Keep immutable exclusive staging: individual reads do not form an atomic
multi-file snapshot. The in-process frozen result retains real bytes; its
canonical catalog omits host paths and survives relocation. CLI emits only
metadata and catalog identity, not a restorable digest-only cache.

The selected set is a conservative distribution metadata set, not proven
minimal/complete compiler semantics. Existing build profiles and budgets remain
unchanged. A future trusted compiler-driver build must explicitly pair these
bytes with compiler/native runtime snapshots and its own reviewed limits. No
shared proc-macro/static library, source tree or component script is copied by
this metadata entry. VER35ad adds a separate explicit support entry; see
ver35-compiler-support.md. Official distribution preparation occurs separately and does not
authenticate source-to-binary correspondence merely by generating pins.

Both source and compiler binding remain not-established; capability verdict and
eligibility remain not-evaluated. The catalog's compiler commit is expected
context, not proof of a compiler binary's origin. Typed inventory/effect/trait/
callback/dependency closure, generated interfaces, independent runtime evidence,
Warrant/policy/source/artifact binding and hardware approval remain required.
Future CAS02 storage needs a new reviewed profile. F13 unavailable; no registry,
account/key operation, driver build or semantic certificate. VER35aa/ab, #21232.
