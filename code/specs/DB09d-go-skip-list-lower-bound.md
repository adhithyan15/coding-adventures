# DB09d — Qualify lower-bound seek in the standalone Go skip list

Improve the existing generic `skip-list` package. Keep it independently
importable with only standard-library dependencies. The caller supplies a
strict weak ordering. The search returns the first element for which
`less(element, probe)` is false, or the zero value and false if no such
element exists. A nil receiver also returns the zero value and false.

Use existing indexed forward links to seek from the top populated level.
Do zero heap allocations when seeking with a non-allocating comparator.
Share the existing read traversal where it keeps lookup semantics intact.
Keep insert's comparator-equal replacement, delete behavior, and the
existing public API. Values retain their normal language reference
semantics. Cloning the index copies its structure while reference-typed
payloads may still share storage. The caller must keep comparator-visible
fields stable while stored, and serialize access involving mutations.
Concurrent containers and LSM record ownership belong to their own
packages.

Use a portable operation trace with insert, replace, delete, seek, and
ordered contents, including exact match, a gap, an empty set, and no
successor. Pin an independent model on ascending, descending, and
composite record comparisons. Verify every seek in bounded generated
histories against a sorted reference. Measure zero seek allocations and
count comparator visits in reproducible populated-list cases to
distinguish indexed search from a base-level scan. Include regressions
that detect skipping equal values, returning a predecessor, and scanning
every element. Keep these measurements separate from the portable
ordering results.

Run native unit, property and guided fuzz checks, both build recipes,
race, vet, tidy, Linux/386 execution, and Windows compilation. Validate
the exact affected package graph and exercise existing downstream
packages. Initial trace data can live with the Go tests. When the
second lane adopts it, share one tracked trace and register its readers
with the repository's test input routing. Each supported language must
eventually qualify its standalone package against the same observable
contract. Existing implementations are candidates for that qualification.
