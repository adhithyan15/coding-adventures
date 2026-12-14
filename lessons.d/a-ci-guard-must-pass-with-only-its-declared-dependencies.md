---
category: CI & GitHub Actions
---

# A CI guard must pass with only its declared dependencies

In the pre-correction NN62 implementation, the normalization guard passed in
the shared development Python environment but imported `yaml` while required
metadata installed only `jsonschema==4.26.0`.
An isolated environment without system site packages reproduced the missing
import, including through the actual portfolio loader and selected entry. The
existing registered Torch guard passed, so local aggregate success did not
qualify this new dependency boundary.

That describes the pre-correction parser-backed implementation and remains
historical provenance. The current hosted observer does not import or require
PyYAML; it uses the standard library and existing repository `job`/`step`
helpers for its closed workflow profile. Preserve exact owned-job and command,
compiler, working-directory, environment and condition checks, supported
canonical and quoted forms, and fail-closed refusals for unsupported syntax.
Do not claim general YAML or shell semantics.

Qualify the actual registered entry in an isolated environment without system
site packages, using only the declared `jsonschema==4.26.0` bootstrap and its
transitives. Retain the current yaml-import-denial and unsupported/masked
bootstrap controls. Private legacy YAML machinery may verify fixture truth only;
it must remain outside hosted imports. The earlier isolated missing-import and
removed-declaration results remain historical evidence. See
`lessons.d/an-exact-ci-tool-pin-does-not-approve-a-new-third-party.md` for the
current policy. A shared host's installed modules are not evidence for the
declared CI profile, and this bounded profile does not reproduce the whole hosted
image.
