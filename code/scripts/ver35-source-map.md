# Local compiler source-map correspondence

`ver35_source_map.decode_source_map(payload, profile=..., sources=...)` compares
a canonical bounded compiler-data packet with independently admitted original
UTF-8 source bytes. It is pure: no source provider, filesystem, CLI, process,
network or permission backend is acquired. Caller-selected trusted context fixes
one of two exact root/module path pairs, never candidate-selected filenames.

Raw SHA256/length must match the original bytes. Normalized SHA256/UTF-8 byte
length must match the pinned Rust1.100 algorithm: remove one initial UTF-8 BOM,
replace CRLF with LF, preserve later BOMs and lone CR. Default Linux rustc
SourceMap hashes use MD5; the separate future native producer must explicitly
select and check SHA256. No native production is implemented by this receiver.

Two local rows in fixed path order and the sorted imported/virtual index arrays
must partition all contiguous snapshot slots exactly once. Imported/virtual
records stay unprojected. Counts, types, paths, fields and compiler/invocation
context are closed; packets must use exact canonical JSON plus one LF. Limits
are64KiB JSON, depth4,16384 structural nodes,4096 slots and8MiB per source.
Unknown data or any mismatch raises a fixed SourceMapError without raw data.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_source_map.py

Results are frozen data with tuple rows/indices and canonical bytes. describe()
returns identities/counts and matched-data-only correspondence, never raw source.
Even an invented matching packet with no unprojected slots remains
not-authenticated/not-established/not-evaluated. SourceMap is a snapshot, not
a complete file-loader/binary-read audit, module/import/alias/cfg binding,
dependency/effect analysis, compiled-output receipt or publication approval.
The future installed assembler must first admit the separate14-source/17-member
core/alloc archive. Expected-source origin, native producer coverage and complete
evidence/policy/owner closure remain required. F13 stays unavailable. See
[VER35aq](../specs/VER35aq-local-source-map-correspondence.md), #21258 and #21256.

[VER35en](../specs/VER35en-direct-source-map-controls.md) replaces imported host/
size/hash substitutions with direct byte controls. Both fixed profiles admit
two original sources exactly8MiB each; every8MiB+1 source position refuses
its fixed budget, including when metadata is malformed. This pins source-error
precedence before JSON admission, not hash call counts or host isolation.
Callback-object and unsupported provider/limit-hook controls preserve the
required profile/sources data API. All original normalization, identity, slot,
privacy and unevaluated assurance assertions remain; no compiler-origin claim.
