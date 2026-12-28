# R0b literal CPU qualification

Spec amendment `ae11e882de` preceded implementation. This slice keeps the R0a
grammar/data profile unchanged and lowers only literals/raw sequences to
target-independent public IR. Compilation always enters the checked VM boundary.
Source and raw-group spans are retained. The default is prefix `AtStart`, with
explicit WholeText/Search operation constraints and typed source/translation/
core refusals. No foreign frontend/snippet path or host runner is registered.

## Evidence stages

The first ordinary package test run passed 14 unit tests, 3 independent-model
tests, 1 offline native-observation test, 2 grammar/ledger tests and 2 doctests.
The tests retain six independently authored IR/value/span cases, a finite
Unicode/NUL input model, exact/one-under lowering budgets, checked core refusals
and owned faults for scope/order/spans, budgets, child ids and storage.

An independently prepared immutable fixture contains 111 source patterns and
5,370 scope/text cells. Its SHA256 is
`2eb9ff364756cd4e18e36d08c89dc9dde04e61de35050035855a12072b822bbe`.
Offline reference observations from a separately source-built Rosie v1.4.1
library have SHA256
`0b27d32a6a5338dae8cf3058a31320fdfa213bcc1fdd24c92f848d3fea7d7a56`.
The CPU tests pass all 5,370 retained cells and check positive native API status,
raw JSON byte-span normalization and fixture/provenance identities. These are
the same finite cells in two evidence stages, not 10,740 independent examples.

AtStart is native prefix behavior; Search/WholeText are documented host adapters
for this fixed-literal-only profile. Native execution used 7,996 prefix queries
and all 111 unchanged sources compiled. The reference collector, build identity,
logs, source/loader metadata and raw frames are retained under
`evidence/r0b-reference/`. They are inert evidence, never a shipping provider.
This is not official prebuilt-binary parity or general Rosie compatibility.

## Qualification still in progress

The source checkpoint precedes package BUILD, formatting/Clippy/policy completion
and the separate source-bound coverage diagnostic. No Ready/release claim is
made by this checkpoint. Local compilation uses a private Cargo target with
debug information disabled, incremental compilation disabled and one build job;
the crate's test profile retains opt-level 2, debug assertions and overflow checks.
Windows BUILD has not been locally executed. Generic checked-core operations
outside Boolean/selected-span queries acquire no Rosie qualification.
