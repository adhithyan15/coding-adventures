# VER35dz — Raw coverage filename strings without path authority

Work item #22007 under #22005/#21303/#21161/#21158. Compose on reviewed raw
envelopes locally; main publication and qualification remain separate. Existing
PR babysitting/publication priorities stay first. Commit this contract before
implementation. No native parser or binary execution.

## Original-byte API and exact fixed wire profile

Add `ver35_coverage_filenames.decode_coverage_filenames(payload)`, accepting
original immutable ELF bytes only. Re-admit unchanged VER35dy Version7 classic
envelopes and all earlier profiles/bounds. No caller DTO, path, directory,
version, inflater/backend or limit option. Profile-name/symbol bytes remain
opaque; this slice decodes only every module's filename-string payload.

Pinned public LLVM0a5579eb649d3634a9c30ac873300cc2944fa070
CoverageMappingWriter.cpp39-64 emits three unsigned LEB128 fields:
NumFilenames, UncompressedLength, CompressedLengthOrZero, followed by either
literal or zlib bytes. CoverageMappingReader.cpp105-184 defines the initial
compilation-directory label for raw Version7. Preserve labels as reported
bytes; do not perform its later host-style path joining or normalization.

Require canonical unsigned64-bit varints, at most10bytes, with no redundant
terminal zero groups, overflow, missing termination or truncation. Count is
1..256 per module and no larger than the remaining encoded bytes immediately
after its own prefix (the pinned reader's initial size guard). Declared decoded
size is1..64KiB and at least the count, since each label needs a length prefix.
Across all modules, at most4096 labels and512KiB declared decoded bytes.
Plan every module header/range and both aggregate bounds before decompressing
any payload. Preserve original prefix/body lengths and compression mode.

Literal mode requires all remaining encoded bytes to exactly equal declared
decoded length. Zlib mode requires the positive compressed length to exactly
equal all remaining encoded bytes. Admit only the ordinary zlib wrapper with
no supplied dictionary. Use the established library with maximum output
declared length+1; refuse if output length differs, stream is incomplete or
unused/unconsumed input remains. No unbounded flush, concatenated stream,
trailing bytes, retries, alternate algorithm or caller decoder is permitted.
Existing raw filename-blob limits remain unchanged.

## Bounded exact labels and immutable derived data

Each decoded buffer contains exactly Count repetitions of canonical unsigned
length followed by that many bytes. Bound each length to0..4096 before slicing,
require its complete extent, strict UTF8 and no NUL, and consume the buffer
exactly. Empty labels and duplicates remain explicit in original order without
deduplication. Entry0 is only a reported compilation-directory label; later
entries are reported filename labels. They are not live paths or file handles.
Do not join, normalize dots, discover files, infer host existence, substitute a
directory or transfer any read/write/execute authority from these strings.

Return frozen original envelopes plus a tuple of filename tables, each retaining
original encoded bytes, exact bounded decoded bytes, header fields, compression
mode and immutable ordered label bytes. Descriptions distinguish original
encoded identities from derived decoded-view identities and give bounded
label indices/kinds/lengths/digests without plaintext names. Errors use fixed
text without source/name/compressed bytes, paths, identities or sizes.

## Controls, publication and remaining gaps

Use independent literal and zlib fixtures with exactly framed ELF/envelopes.
Exercise real per-unit/aggregate count, per-label/decoded-byte caps and+1,
including a combined-max positive within earlier raw caps. Test both modes,
canonical/overflow/truncated varints, malformed sizes, raw input shapes,
incomplete/corrupt/dictionary/concatenated/trailing/over-output streams,
UTF8/NUL/empty/duplicate labels, exact consumption, frozen identities and no
plaintext disclosure. Fixed refusals and independent later-invalid premises
replace runtime patching (CI-S16); do not lower constants or add hooks.

Run meaningful focused coverage, full related local-stack tests, registry,
Ruff/docs/lessons and exact-head independent review before preservation/push.
Retained artifacts may be inspected only as bounded data with details private.
Actual prerequisite main merges and refreshed checks/review precede the PR;
preserve and return the borrowed warehouse checkout after shelving.

This is filename-string data only. Symbol/profile-name decoding, opaque
reference resolution, effective LLVM display paths, counter/region semantics,
source byte/character spans, complete mapping/function/instruction universes,
source/native/production/SDK binding, authenticated origin, complete effects,
capability verdict and eligibility remain unestablished or unevaluated. No
executor/store/provider adoption, native/candidate execution, registry/key/
account/enrollment/F13 or package qualification operation.

## Fresh-main delivery

Deliver #22007 from actual main 6ee8007c56a23ffa42cbc2826f8c3b78ba8aea7c
after raw envelopes merged in #22066. The original contract above remains
normative. Preflight the complete local production and test import closure
against the original shelf, requiring every prerequisite blob to match main.
Commit this specification before tests; copy the original tests and registry
first and observe their missing-module refusal. Then preserve all six original
non-spec file blobs and modes exactly. No imported/global/environment patches,
new decoder knobs, limit reduction, native execution or actual private artifact
inspection are authorized by this delivery.

Run fresh focused coverage and related pure data tests, registry contracts,
source policy, Ruff, docs/lessons and whitespace. Independent exact-head review
precedes a normal push and protected auto-merge. Observe both named native
GitHub Actions gates and actual expected-head merge twice before archiving
the original and final heads and cleaning only this owned delivery checkout.
Filename data still grants no path authority and qualifies no package.

## Delivery observations

The six transitive local production/test prerequisite blobs exactly match
main. Tests/registry committed before implementation and the missing decoder
negative was observed. All six original non-spec blobs and modes remain exact;
one additional workflow lesson records a failed assertion-script field guess.
Fresh checks: 255 related pure tests across 27 modules, zero skips; eleven
focused groups cover all 104 statements and 38 branches. All 39 portfolio
entries are structurally valid; only the new filename command was executed.
The 17 registry contracts pass; both new Python files have zero scoped policy
findings and pass Ruff. Docs/lessons and whitespace pass. No actual native
evidence, candidate, SDK or registry operation was performed.
