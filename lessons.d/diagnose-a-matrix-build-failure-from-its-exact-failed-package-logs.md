---
category: CI & GitHub Actions
---

# Diagnose a matrix build failure from its exact failed package logs

D21e Linux CI job156371032163 failed on reviewed current head
5e4d9cc3679837390775d8f912215a96bcf3e8e9. Its aggregate build conclusion
did not identify the package. Read the actual failed job before editing any
projection or assuming the Go tests were responsible. Verbose passing tests
with Failure in their names must not be mistaken for failures.

Actual logs showed C# EveryNeutralSourceCollectionFixtureUsesTheProductionSelector:
expected25,actual26, with164other tests passing. The matching F# inventory also
said25, and Swift's explicit repository list omitted the new D21e case. Count
the actual corpus families (7local+15repository+4shared) and repair all native
inventories together without weakening selector policy or dropping the case.

Record unavailable local .NET/Swift runtimes honestly and await fresh native
CI; Python structural checks are not native test execution. Re-read the exact
PR head before fixing/pushing, repeat independent review for the new head,
and preserve unrelated runs rather than cancelling them to shorten the queue.
