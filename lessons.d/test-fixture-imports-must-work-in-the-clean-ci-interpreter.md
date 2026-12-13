---
category: Testing & coverage
---

# Test fixture imports must work in the clean CI interpreter

The judge workflow-wiring test imported PyYAML from the warehouse interpreter,
but metadata CI only installs jsonschema. Later installed-validator tests reused
that fixture, so one undeclared import blocked the whole chain before any test
ran. A site-packages-disabled run reproduced the failure. Replace this limited
workflow check with standard-library literal layout assertions and harmless
mutation controls, retaining its trust-boundary assertions. Run the fixture and
its consumers with site packages disabled before calling the branch portable.

Keep indentation when checking literal boundaries. The first attempt removed
four spaces from every line and then mistook nested step indentation for a new
job boundary. Match exactly the two-space noncomment job header instead; test
an inserted extra job as well as the real supported workflow.
