# VER35cd — Fixed use/module direct-primary refusal data

#21304 follows reviewed nineteen-profile measurement #21311 before broader
resolver instrumentation. Existing use/module transports decode top-level
error codes but do not establish unique roots or a direct primary span at
their fixed injected literal. Preserve their existing modes/frames and weaker
claims; this first slice adds only a pure stronger data receiver. No producer
source, command, capture or execution changes; current source-bound coverage
remains a separate historical measurement, not extended by parser unit tests.

`ver35_resolver_refusal.require_resolver_type_error(payload, *, case)` accepts
exactly use-type-error and module-type-error. Own immutable copies of the
existing fixed original fixture bytes, independent of host probe imports.
The use root is the existing no_std/allow-attributes/core/local/use fixture
followed by `pub fn mismatch()->u32 {"deliberate mismatch"}\n`. The module
root prepends its existing ambiguous-glob/non-ASCII lint attributes to that
same use fixture, adds the fixed public primitive-u8 alias, then the same
mismatch suffix. Expected file roles are /input/use-fixture.rs and
/input/module-fixture.rs. Each root's quoted literal region is independently
computed from its own bytes. No caller source/path/code/span/backend override.

Reuse the strict bounded pinned JSON decoder. Require exactly one E0308
top-level error, at most one permitted abort summary and no other error root;
exactly one primary span on that E0308, direct/unexpanded, naming the selected
fixed root and nonempty wholly inside its literal. Secondary spans/warnings
stay non-proving validated data. Child/rendered/message/source echoes cannot
supply root or primary witnesses. Unknown/non-string cases refuse before
decoding. Enforce all existing diagnostic schema/type/encoding/budget limits.

Return a frozen case/span plus fixed source/stderr length/SHA-256 description
with data-only scope, unauthenticated producer, unestablished source binding,
unevaluated capability/eligibility. Refusals contain fixed messages, no raw
payload/source/path. Internally valid fabricated diagnostics can satisfy this
predicate; no compiler/runtime/source-origin/authentication receipt is implied.
Later owning assembly must stage those exact bytes, bind source/native/tools/
runtime/exit/output context and recheck stronger spans before any claim.

Tests independently compare retained fixture bytes and counted literal regions
with both original families; reject cross-case substitution, absent/duplicate/
wrong roots/primaries, repeated abort summaries, expanded/wrong-file/outside-
literal spans, misleading child/rendered/source data and malformed budgets/
schemas/types. Check immutability, fixed privacy, closed overrides and pure
import/computation with denied host backends. Meaningful high coverage, full
VER35/registry/loading/Ruff/docs/lessons/changelog checks and independent
read-only exact-head review before warehouse push. Re-admit the previously
retained real JSON bytes only as data, never restored authenticated/live proof;
fresh owned runtime controls are subsequent work with a separately committed
spec. No native execution, new CLI/store/executor, package/key/account/registry
operation, source/effects closure or F13/eligibility qualification.
