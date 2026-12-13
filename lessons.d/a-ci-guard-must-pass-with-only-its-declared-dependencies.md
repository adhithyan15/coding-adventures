---
category: CI & GitHub Actions
---

# A CI guard must pass with only its declared dependencies

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.

The NN62 normalization guard passed in the shared development Python environment
but imported `yaml` while required metadata installed only `jsonschema==4.26.0`.
An isolated environment without system site packages reproduced the missing
import, including through the actual portfolio loader and selected entry. The
existing registered Torch guard passed, so local aggregate success did not
qualify this new dependency boundary.

Declare the guard's dependency in the exact CI bootstrap that precedes its
required invocation. Pin PyYAML, keep the full YAML semantic checks, and require
the declaration from an independently registered guard. Qualify with a fresh
isolated environment containing only the declared packages and their recorded
transitives. Retain a removed-declaration control and the original isolated
failure. A shared host's installed modules are not evidence for a CI dependency
contract, and this bounded profile does not reproduce the whole hosted image.
