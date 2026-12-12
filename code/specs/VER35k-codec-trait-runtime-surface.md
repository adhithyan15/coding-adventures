# VER35k — Codec trait and supplied-sink runtime coverage

**Work item:** [#21184](https://github.com/adhithyan15/coding-adventures/issues/21184).
**Parent:** VER35, VER08b, #21161.

Extend the pilot's existing source-built runtime exercise beyond the six free
functions. Inventory `Leb128Error`'s public fields, explicit `Display::fmt`,
derived `Debug::fmt` and `PartialEq::{eq, ne}`, and the implemented `Error`
trait's stable default behavior. The public fields allow caller construction;
exercise that shape and actual decode-produced errors. Distinguish std blanket
adapters (such as `ToString`) from package-authored methods; stable Error
downcasts/source traversal and inherited defaults are runtime dependencies, not
new package-generated capability interfaces. Do not claim exhaustive std or
compiler closure coverage from this inventory.

Formatting delegates to the formatter supplied by the caller. Its sink's
authority is a parameter to the operation, not ambient filesystem authority
obtained by the codec. Keep `capabilities: []`. A memory-only recording sink and
a refusing sink are trusted test adapters with no native backend. Verify exact
Display/Debug output (including escaped caller text), successful recording,
immediate refusal and refusal after a bounded prefix. Require `fmt::Error`
propagation, no writes after the first refusal, and no unexpected output beyond
the prefix. Formatting flags and output may vary across the trusted Rust tool
version; pin explicit expected strings for the reviewed toolchain.

Create fixture state in prepare. Invoke all trait methods, std adapters and
formatting callbacks inside the existing armed exercise. Append named results
to the same independent observer/enforcement/negative-control/container gate;
the mandatory Linux profile still requires live observer and Docker rings.
Do not run a fixture before arming to fabricate observed coverage. A sink
refusal is a behavioral assertion, distinct from sandbox violation controls.

Document conditional effects and the current static-analysis gap: an inventory
of six free functions does not certify trait/macro/callback/runtime closure.
These finite runs cover the source-built test target after arming, not the
installed archive or native first instruction. No API/grant widening, F13 pass,
new static certificate, claim-tier promotion or refreshed behavioral proof is
introduced by this slice. Existing Warrant evidence remains separate. Generated
interface and complete source/artifact/evidence/policy binding remain blockers.

Acceptance: compile against the actual public API, run the strict all-rings
runtime target and inspect named results/observation, unit/doc regressions,
package changelog and README inventory, and independent security review before
push. Unavailable mechanisms must fail honestly. No real file/network resource,
registry operation, key/account change or candidate-discovery execution.
