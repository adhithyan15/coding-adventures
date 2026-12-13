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

The journal is capped at256KiB/1024 requests with explicit depth/structural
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
