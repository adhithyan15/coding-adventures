# TypeScript collection release closure

## Scope

This local gate relates six independently packed TypeScript collection
artifacts: DynamicArray, LinkedList, RingBufferDeque, Stack/Queue, HashMap,
and staged HashSet. It does not publish or test ownership of the
`@coding-adventures` registry scope. The source-pinned manifest in
`data/ts-collection-release-closure.json` identifies each exact branch ref,
package tree, version, entry point, runtime dependency and tarball SHA-256.
These are candidate artifacts, not public package versions.

## Closure rule

HashMap `0.3.0` precedes HashSet `0.1.0`; the latter candidate's only runtime
dependency is `@coding-adventures/hash-map: ^0.3.0`. The other four packages
are runtime independent. Source-only `file:` development dependencies do not
enter a packed runtime closure. A local verifier checks the manifest against
the exact tarball bytes and public exports, topologically validates this
release order, and installs each candidate by itself into an empty external
consumer. For HashSet, a loopback npm registry serves only the pinned HashMap
metadata/tarball. Require clean `npm ls --all`, strict NodeNext compilation,
and representative runtime operations for each package. Missing and wrong
HashMap registry artifacts must fail; no ambient public registry access may
make those controls pass.

## Evidence boundary

The gate repeats only artifact and consumer checks. Source package unit,
property, replay/fuzz and SAT feasibility results remain in their own
verification receipts. The local closure does not prove that HashMap `0.3.0`
is publicly available, that the npm scope is owned by this repository, or
that a publisher is authorized. Those are explicit release decisions before
any tag or `npm publish`.
