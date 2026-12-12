---
category: QR / format-marker / file-format specifics
---

# A definition signature must be checked through type equality, not as a theorem proposition

A PIF expected-type probe initially emitted each definition's function type as
the type of a theorem. Function types live in `Type`; they are not propositions,
so the kernel correctly rejected the probe with `TheoremNotProp` before checking
the intended definition signature.

To compare a definition's actual type with an independently built expected
type, state an equality between those type expressions using `Eq` at the
appropriate universe and prove that equality with `Eq.refl`. Continue to use
the expected proposition itself as the theorem type for proposition-valued
helper equations.
