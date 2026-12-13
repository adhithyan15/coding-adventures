# Ordered statement categories are partial data

`ver35_mir_statements.decode_statements(payload)` accepts only bounded canonical
bytes. It independently admits the unchanged combined callee/import context,
then requires every nested MIR body/block/statement count to match an ordered
row. Missing statements cannot become an empty effect set. No CLI, profile,
backend or caller-selected native/source/report override exists.

The closed pinned Rust syntax has twelve statement tags, thirteen assignment
rvalue tags and two nondiverging intrinsic tags. Only assignment accepts rvalue
data; only intrinsic accepts intrinsic data; only storage-live/dead accepts a
scoped local index. Each body's local declaration count includes the return
place and is independently bounded, as are aggregate locals/statements. The
512KiB/depth20/100000node limits precede parsing; nested receivers keep their
own unchanged tighter guards. Canonical sorted compact ASCII JSON ends in LF.

Frozen records retain packet bytes and exact nested context. Descriptions expose
identities, structural counts/categories and explicit gaps. Types, places,
operands, constants, aliasing, borrow/provenance and instance detail remain
unprojected or unresolved. Thread-local/pointer/intrinsic tags do not establish
their effects. Same-execution, source/SDK/metadata/effect/semantic closure remain
unestablished; producer origin unauthenticated, capability/eligibility unevaluated.
Even an invented zero-statement context never becomes a purity certificate.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_mir_statements.py

The tests cover every tag through a complete positive premise, exact coverage
and order, independently valid nested mismatch, malformed shapes/local bounds,
real aggregate-local limits, a disabled nested-count premise against the private
aggregate defense, bounded canonical parsing, immutable input/models and pure
import under denied host backends. Oversized private-helper data is not claimed
to pass the stricter public wire boundary.

This is only a pure receiver. Native production, harmless fixed controls,
installed composition, source/type/place/operand/dependency/implicit effects
and fresh native coverage remain separate. Preserve all older receivers and
native/compiler/installed surfaces. See
[VER35cr](../specs/VER35cr-mir-statement-categories.md), #21345/#21331 and
#21161/#21184. No package execution, release qualification, registry/key/account
operation or F13 availability follows.
