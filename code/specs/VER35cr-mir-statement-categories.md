# VER35cr — Ordered statement categories remain partial compiler data

#21345 under #21184/#21161/#21158 follows installed VER35cq. Existing MIR
terminators and statement counts cannot describe operations within a block.
Add a separate pure bytes-only `ver35_mir_statements.decode_statements(payload)`
receiver, no CLI/profile/backend/override. Native emission and installed owning
capture follow separately; neither source nor invented data establishes effects.

Exactly one canonical ASCII sorted compact JSON object plus LF, at most512KiB,
depth20 and100000nodes. Root fixed strings: schema ver35-mir-statement-categories-v1,
scope local-function-and-associated-function-statement-categories, profile
core-alloc-v1, context_relation single-compiler-context-data, capability_verdict
and eligibility not-evaluated, semantic_completeness not-established. Only two
additional fields: context and bodies. Independently admit context using the
unchanged strict VER35co combined receiver; never join an independent snapshot.

Bodies match every nested context.callees.mir body exactly in existing owner
order. Each body has exactly owner, local_count, blocks. local_count1..4096
includes the return place; aggregate local declarations at most65536. Blocks
have exactly index and statements, match every nested MIR block in order and
number, and retain exactly that block's statement_count rows. Total rows at
most65536, independent of earlier receiver guards. Statement rows have exactly
index, kind, rvalue, intrinsic, local; indices are contiguous from zero.

Use the exact pinned Rust0ef1bc386059596dada8fb65b50425aab2ea637a MIR syntax,
no Debug/lexical labels. Twelve statement tags: assign, fake-read,
set-discriminant, storage-live, storage-dead, place-mention, ascribe-user-type,
coverage, intrinsic, const-eval-counter, nop, backward-incompatible-drop-hint.
Assign requires one of thirteen rvalue tags: use, repeat, ref, thread-local-ref,
raw-ptr, cast, binary-op, unary-op, discriminant, aggregate, copy-for-deref,
wrap-unsafe-binder, reborrow; all other statements require rvalue null.
Intrinsic requires intrinsic assume or copy-non-overlapping; others require
intrinsic null. Storage-live/dead require local integer within this body's
local_count; all others require local null. Booleans are never integers here.
No omitted detail, arbitrary kind or unexpected field becomes a fallback pass.

Frozen models retain exact canonical packet, nested context and immutable ordered
body/block/statement records. Descriptions retain identity, nested description,
body/block/statement/local-declaration counts and finite category counts only.
Types/places/operands/constant/borrow/aliasing/provenance detail remains unprojected,
statement effects not-analyzed, instances unresolved, source/SDK/metadata/effect/
semantic closure not-established, same-execution not-established and producer
origin unauthenticated. Capability/eligibility remain not-evaluated. A thread-local
or pointer category must never acquire an effect verdict from its name. Storage
indices are structural labels, not grants or full local-use coverage.

Test all statement/rvalue/intrinsic tags in a complete positive premise; exact
owner/block/row coverage, strict order/contiguity and count/type/local/aggregate
bounds; assignment/nonassignment/intrinsic/storage confusion; unsupported/extra/
missing fields; independently valid nested-context drift; canonical/duplicate/
size/depth/node failures; frozen models, input immutability, cold import/backend
denial, fixed private errors and API override refusal. Demonstrate a valid
zero-statement snapshot remains unauthenticated, unqualified partial data.
Meaningful high coverage/full VER35/registry/Ruff/docs/lessons checks and exact
head independent review before warehouse push. Preserve all old receiver/native/
compiler/capture/installed surfaces. No fresh native coverage is claimed.

Before later native work, size the real emitter against current62633-byte source
and unchanged65536-byte cap; conditional sealed module bundle #21331 is a separate
dependency if needed. Exact native query/category/body/source/tool correspondence,
harmless controls, installed composition and later type/place/operand/implicit/
SDK effects still require separate work. No package executes or release qualifies;
F13 unavailable; no registry/key/account operation.
