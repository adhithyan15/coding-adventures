# Preloaded parser source request journal

`ver35_loader_journal.decode_loader_journal(payload, profile=..., sources=...)`
is an independent pure receiver for a future closed compiler source loader.
It checks canonical bounded JSON, fixed fixture/core contexts, exact original
UTF-8 source identities and a finite request prefix. BOM/CRLF are not normalized
when checking served source bytes. No host backend is acquired.

The contract models text, binary, existence and fixed working-directory
requests. Text can be served only from the two admitted sources; other text
and every binary acquisition are denied. Existence is a closed-map membership
answer, so an unknown name returning absent is distinct from a denied byte
read. No arbitrary requested filenames are retained in request records.

`require_preloaded_reads` additionally rejects denied reads/budget exhaustion
and requires actual root/module text service plus a fixed cwd request. A frozen
decoded journal may describe denied requests or an exhausted prefix without
satisfying that predicate. A finite invented journal is never authenticated
compiler evidence or release approval.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_loader_journal.py

The journal is capped at 256 KiB/1,024 requests with explicit depth/structural
bounds. Budget exhaustion records a full captured prefix and leaves subsequent
requests unknown. Frozen descriptions expose identities and fixed counts only,
preserving unauthenticated origin and unestablished source-loader/dependency/
semantic completeness. Compiler metadata/sysroot/native-library access is not
covered by this parser interface.

Native FileLoader enforcement, actual include/text/binary/budget controls and
installed composition follow separately. Existing source/import snapshots are
not upgraded. No capability/eligibility evaluation or qualified package; F13
stays unavailable, with no registry/key action. See
[VER35bc](../specs/VER35bc-confined-source-loader-journal.md) and #21274.

The direct-input controls exercise both 8 MiB source roles in both profiles and
8 MiB+1 in each position, including source-budget error precedence over malformed
JSON. They preserve a complete 1,024-request required-read journal separately from
a full exhausted prefix, and distinguish actual JSON limits from canonical
journal validity. Exact-type caller objects and unsupported provider/parser/limit
hooks are rejected by the existing closed API. No host-function or module-limit
replacement is needed. These are data outcomes, not cold-import, host/kernel
isolation, complete-effect, source-loader or authenticated-origin proofs. See
[VER35er](../specs/VER35er-direct-loader-journal-controls.md) and #22028.
