---
category: Testing & coverage
---

# Compiler control mocks must return fresh bundles and reserve unique injected aliases

VER35bb's first multi-root controls reused one mocked tool-bundle dictionary.
The trusted staging helper adds admitted inputs to that dictionary, so the
second mock call returned already-populated destinations and correctly refused
the collision. Use a side effect returning fresh mappings on every call, just
as the real bundle collector does. Do not weaken the production path policy.

The shared inert base packet also already declared self as std. Appending the
self-as-std control then created two matching intended aliases. Give the base
fixture an unrelated original alias and retain the unique injected alias rule.
These were test-double mistakes, not evidence that the compiler controls failed.
