## 0.8.0 — source-language display convention: Ruby booleans (`true`/`false`)

Emits the display-convention selection (SIR display-convention spec) for the
TypeScript backend — the **last** of the five backends, completing the boolean
convention across the whole stack. A **Ruby**-sourced module now emits
`__Sir.setDisplayConvention("ruby");` once after the runtime import, so a
translated `puts true` prints `true` instead of the Twig/Lisp `#t`. Requires
`@coding-adventures/sir-runtime-core` ≥ 0.1.10 (which adds
`setDisplayConvention`).

Non-Ruby modules emit **nothing extra** (the setter uses the already
namespace-imported `__Sir`, so there is no new import either) — existing Twig
output is byte-for-byte unchanged. The emitted argument is a hardcoded `"ruby"`
literal chosen by an exact `source_language == "ruby"` check (never
source-derived → no injection).

Scope: booleans only (the flagship divergence); `nil`, symbols, string
`inspect` quoting, and the Ruby hash `=>` form remain follow-ups per the spec.
Verified: the core lib's `setDisplayConvention`/`toDisplay` under `vitest`, and
an emitter unit test asserting a Ruby module emits the setter while a Twig
module does not.

