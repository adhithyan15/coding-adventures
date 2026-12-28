### Changed — bounded singleton sequence literal views

Recognize exact nonempty literal choice arms behind singleton Seq groups through
one borrowed, iterative compiler view. Original tree/depth/policy checks, source
spans and unshared ambiguity Layout remain; capture/assertion/window/repeat/empty/
multi-child/class shapes stay opaque. No public IR rewrite, persistent cache,
new backend, SIMD activation or runtime budget-check change is introduced.

Price two administrative passes, bounded wrapper follows, repeated emission and
additional trie construction before new view/vector/trie work. Reuse temporary
compiler work storage. Direct-only and explicit Off pricing stays unchanged;
newly probed shapes have explicit conservative near-limit CompileLimit refusals.
Add cross-operation/policy/extent, exact-price/source-diagnostic/opacity controls
and owned work-omission/order/capture faults. Source qualification and native
performance evidence remain pending; no speedup or release acceptance is claimed.
