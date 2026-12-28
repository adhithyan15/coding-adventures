### Added — explicitly bounded fixed-width CPU choices

Added opt-in parse/translate/compile choice APIs and an inert syntax description
that retains original group spans. A separate canonical grammar and native
projections recognize recursive parenthesized sequences/choices. Every arm must
have equal positive UTF-8 byte width; the new profile conservatively refuses CR
in decoded matching data. Legacy entry points, defaults and CR semantics remain.

Global source/class/work, group/per-choice/aggregate-arm, semantic node/storage
and candidate IR node/edge/data budgets precede their respective ownership
stages. No Cartesian expansion or direct instruction authorization is exposed;
compilation always enters the checked VM with unchanged policies and budgets.
Owned stage/storage/guard/semantic faults and independent finite model/IR,
official-reference, grammar and source-span cases cover the new profile.

Finite Boolean/full-span parity does not establish resource equivalence across
different IR shapes, general language compatibility, performance or a safety
proof. Dependency/capability grants and executor defaults are unchanged.
