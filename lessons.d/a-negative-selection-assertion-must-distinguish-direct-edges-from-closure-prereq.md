---
category: BUILD files & dependency management
---

# A negative selection assertion must distinguish direct edges from closure prerequisites

A package can be selected as another changed package's prerequisite even after
its own direct edge is removed. In a dependency graph, asserting that the
package is absent from the final affected set confuses those two causes and
rejects a valid build plan.

When a test mutates one edge, assert that the edge is absent in the mutated
graph. Separately assert the expected affected packages, including prerequisites
required by other selected consumers. Keep positive and nonconsumer controls so
the test still detects accidental broad selection.
