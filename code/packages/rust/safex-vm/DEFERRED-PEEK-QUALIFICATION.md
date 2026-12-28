# Deferred Reference scalar advancement

After a Reference match, the scanner needs the following scalar width only
when an empty unanchored match continues. It now performs that lookup after
the visitor continues and the anchored-scope return. Nonempty continuation
uses the match end directly. Immutable UTF-8 input, checked endpoints, empty
match suppression, EOF termination and all resource/visitor/receipt ordering
remain the contracts. Bulk execution uses its existing separate path.

The [source-bound summary](evidence/deferred-peek-summary.json) records public
source blob IDs and finite check counts. Owned tests compare the old eager
placement with the new placement, complete Usage/first errors/receipts/traces,
and all public match operations. Per-call test counters distinguish required
lookup requests; early-stop and extra-scalar faults have finite Unicode
witnesses. These are functional checks, not measurements of CPU instructions
or latency.

Qualification continued after a test-only type correction. The complete
trace phase passed 179 units, 22 integration binaries and 14 doctests.
Nontrace compilation then found an unconstrained empty Vec in one test
snapshot. Two explicit Vec<u8> annotations preserve the types already fixed
under trace; no production input changed. After the correction, all trace
targets compiled, the nine affected trace controls passed, all 178 nontrace
units passed, and nontrace fuzzing passed 11 tests with five existing long
campaigns ignored. This is not one full BUILD run at the final revision.

After integrating published Rosie choices, that frontend passed 48 tests in
nine suites. The VM and its selected source/dependency closure remained
identical. VM formatting, all-target trace Clippy, all five shipping-library
checks and repository policies passed. One local shipping check initially
failed because its sparse view omitted tracked frontend modules; exact tracked
source was materialized and only the failed check tail was resumed.

The isolated unit coverage diagnostic passed 177 tests; the two expensive
unchanged checker tests were exercised by the functional phases above. LLVM
file lines were 670/724 for checked.rs and 828/846 for vm.rs. Unique annotated
rows have a different scope: 644/696 and 586/604 respectively, with interleaved
test hooks included. The shipping-only scalar expression and callsite are
absent from unit mapping; shipping integration execution is separate and has
no claimed line percentage. This is not branch coverage or a safety proof.

The additional lexical analyzer still fails with 32 findings on both baseline
and candidate; source-coordinate normalization shows the same findings.
No clean capability certificate or waiver is claimed. Detailed diagnostic
records remain privately retained. No performance measurement or speedup is
claimed for this slice.
