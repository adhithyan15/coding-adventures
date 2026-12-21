# Typed function MIR projection receiver

ver35_mir_projection.py is a pure byte/profile core for VER35aj's closed
partial typed MIR format. It has no CLI, host reader, backend or native
producer. Use only an externally selected expected profile:

    from ver35_mir_projection import decode_projection
    projection = decode_projection(payload, profile="fixed-fixture")
    diagnostic = projection.describe()

The receiver independently decodes a nested VER35ag inventory, fixed compiler/
target/edition/phase/configuration claims, function coverage partition, bounded
ordered blocks, typed terminator/successor structure and unresolved callee
operands. Every function/associated-function inventory row must occur exactly
once as a projected owner or an unavailable function. Other claimed MIR keys
remain explicit unprojected obligations. A record cannot omit one function
and still satisfy that partition, but the receiver cannot prove that either
the inventory or MIR key claims enumerate the actual source correctly.

Definition operands are compiler-local crate/index identities with generic
arguments not-projected and instances not-resolved. Function pointers remain
unresolved. A local callee must name a known callable inventory row; external
references must exactly match the bounded external crate table. Stable crate
IDs are compiler64-bit hashes, not cryptographic provenance or content hashes.
No pretty paths, names, spans, source statements or arbitrary extensions are
accepted. A FnDef operand does not resolve trait dispatch or generic instances.

Bounds are512KiB canonical ASCII JSON, depth12,100000 punctuation nodes,
4096 inventory definitions,1024 external crates,2048 total blocks,65536 total
statement counts and256 successor targets per block. Unknown/unsupported
terminators, duplicate/dangling/incorrectly typed indices, omitted functions,
unexpected claims, over-budget or noncanonical input refuse without raw data
in the error message. Frozen records retain the original immutable bytes.

Descriptions expose only structural counts/identity and fixed capability/
eligibility not-evaluated, semantic/source binding not-established and producer
origin not-authenticated. Even fabricated internally consistent empty input
gets these states. Supported terminators are not classified as safe effects;
statement/rvalue/type operations, predicates, cleanup labels, instances,
dependency/dispatch/callback and implicit drop/panic/allocation effects remain
uninterpreted. There is no whole-program, honesty or qualification verdict.

Pinned compiler source research cautions that optimized_mir cannot be queried
for ordinary constants and earlier MIR/THIR representations can be stolen.
The future producer under #21244 must select safe real MIR keys, exhaustively
match typed compiler variants, retain unsupported/unprojected obligations,
exercise controls and bind exact admitted sources/tool/runtime/output context.
This first receiver slice implements none of that native/installed capture.
F13 unavailable; no registry, hardware/key/account operation. #21245.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_mir_projection.py

[VER35ep](../specs/VER35ep-direct-mir-structure-controls.md) replaces lowered
limits and cold-import/host/sys.modules substitutions with direct original
bytes. Both profiles admit2048 actual blocks per body and in aggregate,
reported statement_count totals65536, and1024 actual external-crate rows with
complete typed call references; each relevant +1 reaches its fixed guard.
Reported counts are not projected statement/effect records. Real JSON depth/
node arrays and padded transport witnesses retain their field/JSON/canonical
refusal scopes, distinct from full data admission. Empty invented data stays
unqualified; closed provider/callback-object controls are not host isolation.
All original terminator/operand/function-partition assertions and production
APIs/limits remain unchanged; no compiler or dispatch/effect proof follows.
