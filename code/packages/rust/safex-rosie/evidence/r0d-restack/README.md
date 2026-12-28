# R0d fixed-width choice CPU qualification

The opt-in, capture-free fixed-width ASCII choice profile was requalified after
Rosie class parent #24087 merged. Its full feature patch is unchanged from the
published R0d feature, and the production, test, fixture, grammar, BUILD,
capability and selected dependency identities match that original source.

The complete package BUILD passed 48 tests across nine suites: 32 unit tests,
13 integration tests and three documentation tests, with no ignored tests.
Package format, all-target Clippy with warnings denied, shipping-library,
dependency inventory and repository policy checks passed. Direct capability
analysis covered 13 files and 113,844 bytes; four dependencies remain unanalyzed
gaps. No transitive capability certificate is claimed.

The integration tests compare the retained, source-built Rosie observations and
independent finite models. They do not execute Rosie again or establish general
dialect compatibility. Positive equal ASCII byte widths and source-order choice
remain requirements. Default literal/class profiles retain their existing
acceptance and refusals; unsupported PEG features remain outside this profile.

Historical source coverage remains bound to its original source, executable and
profile. This restack adds no fresh coverage, native speed, SIMD or broad engine
ranking claim. Windows BUILD commands were inspected for parity and were not
locally executed. The fresh test target is separate from historical artifacts.

The public JSON contains repository-relative source identities, numeric check
outcomes and explicit limits. Raw local logs, workspace paths, connector
envelopes, transport receipts and lease snapshots remain private and are not
public artifacts. The public summary does not claim public reproduction of those
operational records. The checked-in source, tests and frozen semantic fixtures
remain the public functional checks.
