# SAFEX29: Paper evidence, datasets, and a reproducible corpus study

## 0. Status and research questions

Proposed evaluation protocol; no new coverage, performance, or safety result is
asserted. This is a corpus-and-systems study, not a participant survey. It
evaluates [SAFEX20](SAFEX20-readable-pattern-language.md),
[SAFEX21](SAFEX21-pattern-vm.md), [SAFEX22](SAFEX22-standard-built-ins.md), and
[SAFEX26](SAFEX26-execution-plans-and-simd-compilation.md)–
[SAFEX28](SAFEX28-rosie-frontend.md).

- RQ1: Which precisely defined failure classes does checked construction or
  execution exclude/bound, under what assumptions and evidence?
- RQ2: What share of real patterns compiles unchanged, has an established SafeX
  translation, or is refused, and for what reasons?
- RQ3: Which computations are eligible for bulk/native SIMD execution, and what
  are the latency, throughput, compilation, code-size, and memory tradeoffs?
- RQ4: Do supported unchanged sources from different frontends receive equivalent
  results and backend selection through the common IR?

The owner's proposed 90% practical coverage is a hypothesis, not an acceptance
threshold or a result. There is no fixed performance stopping target. Readable
syntax is a design goal; reduced human error, improved comprehension, or adoption
is not claimed without appropriate participant evidence.

## 1. Dataset inventory and provenance

The user-supplied `FSE18Artifact-DavisCoghlanServantLee.zip` was inspected as data,
without executing artifact scripts. Its SHA-256 is
`d90fee8a9fc5b8c74e53b3f22cce3777831dcb0bfe1fc77a346e7c474e67f3d7`.
The embedded `EcosystemREDOS-FSE18/data/uniquePatterns.tgz` has SHA-256
`72aa0864345f46e1b2993dfccb9e7c242e264edd3fb36d1d774364e25da0d873`.

| Member | JSON records / distinct patterns within ecosystem | SHA-256 |
|---|---:|---|
| `npm-uniquePatterns.json` | 349,852 | `47d7ab3dda64f26edfd6a8069992556564008319cae08be8f6c374ba2d0a2f5d` |
| `pypi-uniquePatterns.json` | 63,352 | `8be8f414313a270d1444f563e47055aa7dcda57d3c9f15ff6fcb0087f503bd4a` |

All inspected records parse as JSON with string patterns. Each ecosystem
contains one empty pattern; cross-ecosystem duplication is not yet measured.
The 413,204 combined entries are not claimed as globally distinct patterns.

The historical extractor accepted only `0 < len(pattern) < 2000`. It excluded
one empty and eight long PyPI patterns, yielding the 63,343-entry development
file (SHA-256
`bb4116440d07c34c7e21d75b30f1df8e72dcb050ee7dccd41d0c449dfe8c6eaf`).
The same filter would exclude one empty and 292 long npm patterns. These are
selection exclusions, not invalid patterns or measured VM refusals. New coverage
accounting MUST start from the full source inventory and report each disposition.

This anonymized pattern corpus contains neither original call-site context nor
an independent intended-language specification. It supports historical pattern
coverage; by itself it does not establish contemporary task frequency, correct
application behavior, or real input distributions. Existing 49-case timing data
is development/profiling evidence, not a representative held-out paper result.

The current regex adapter supports subsets of Rust regex and ECMAScript Unicode
mode, not a general Python dialect. Passing a PyPI string through the Rust
profile is a named translation experiment, not unchanged Python compatibility.
Likewise, anonymous npm pattern strings without original flags cannot establish
the original JavaScript call's semantics. Modern collection must preserve flags
and call context. Python compatibility needs a separately specified profile and
independent Python reference agreement before being counted as supported
unchanged; this protocol does not invent that frontend. Out-of-dialect and
unknown-option cases remain visible in the coverage flow.

Additional candidates: the 2019 Lingua Franca/generalizability corpus and the
2025 RegexReuseDB/RegexCompBench dataset described in
<https://arxiv.org/abs/2503.20579v2>. Their availability, exact version, license,
checksums, data schema and overlap must be verified before use. Reported paper
counts are not locally verified acquisition. Pomsky/Rosie upstream fixtures are
conformance data, not evidence of ecosystem prevalence.

The FSE archive includes an MIT license for the artifact software/documentation.
That observation alone is not an independent determination of redistribution
rights for every mined pattern. Preserve notices and review the data terms.
Until redistribution is established, release retrieval/extraction recipes,
identities and aggregate results while keeping raw patterns outside Git. No
corpus tarball or raw `candidates.jsonl` is committed by this specification.

## 2. GitHub search and collection population

GitHub code search is a discovery aid, not a census/export of all hosted code.
The [REST search documentation](https://docs.github.com/en/rest/search/search#search-code)
documents a maximum of 1,000 returned results per search, default-branch and
file-size restrictions for its code-search endpoint, rate limits, and possible
incomplete results. The
[web code-search syntax](https://docs.github.com/en/search-github/github-code-search/understanding-github-code-search-syntax)
also supports content regular-expression queries; searching with regex syntax
does not identify every source-language regex literal or its meaning. REST and
web search are different interfaces. Record which one is used and its observed
limits; never infer a global count from result pages or query partitioning.

For a contemporary primary study, define a registry population first: npm for
JavaScript/TypeScript and PyPI for Python. These ecosystems align with FSE'18
and offer identifiable package versions. The collection manifest records a UTC
snapshot boundary, registry metadata snapshot/digest, inclusion rules, release
selection, download identity, licenses, and source/repository mapping.

Initial design: a 200-package pilot per ecosystem, followed by a preregistered
sample of up to 10,000 packages per ecosystem, subject to available population
frames and pilot resource/variance estimates. Pilot packages are development
only. Freeze the final sample size and strata before confirmatory extraction.
Select one latest stable release at or before the snapshot for each sampled
package; retain failures, unavailable/deleted packages, and metadata gaps in the
flow counts. Packages without regexes are valid observations, not exclusions.

Use reproducible random sampling within declared age/popularity strata when
consistent statistics are available. Missing popularity data has its own stratum;
it does not justify dropping less visible packages. Record inclusion
probabilities and use appropriate weights for population estimates. If only a
partial registry frame is obtainable, restrict the population claim to that frame.
Top-download-only results are reported as a popularity-selected cohort.

Downloaded version tarballs are the primary reproducible source. Repository
snapshots MAY add missing call-site context, pinned to a commit with a documented
version mapping. GitHub discovery samples, forks, generated/vendor code, tests,
and documentation are separate labeled cohorts. Package families, mirrors and
shared repositories must be grouped to prevent apparent independent replication.
No package install hooks, build scripts, imports, or mined program code run as
part of extraction. Honor service access/rate rules and retain retrieval errors.

## 3. Extraction and data records

Use pinned syntax-aware extractors, with independent precision/recall fixtures.
Preserve raw spelling/encoding identity, decoded pattern, dialect, flags, API
operation, source span, package/version, project family, provenance and license.
Regex literals, constant string arguments, and bounded statically resolved
construction are distinguished. Unresolved dynamic construction remains counted
as unresolved; do not guess values or run the program to discover them.

Grep candidates alone are not a verified regex corpus. Parser failures, unsupported
source syntax, truncated files, decoding problems, extractor limits, excluded
directories and unresolvable API calls each receive explicit counts. Extractor
error estimates are distinct from regex correctness estimates. Preserve which
observations are occurrences, unique spellings, normalized patterns, and projects.
Do not normalize away dialect flags, capture semantics or anchoring behavior.

The data schema MUST distinguish `observed`, `synthesized`, and `translated`
source, and observed versus generated input text. Each record includes stable
IDs, original/derived parent IDs, provenance and transformation version. Raw
source may remain external; a public manifest holds its digest and retrieval
recipe. Invalid/unsupported records remain in total flow accounting.

Only independently specified domain tasks support correctness-error claims.
Format standards and separately authored recognizers supply task contracts;
shape detectors supply candidate labels, not ground truth. Unknown intent stays
unknown. The earlier reported 18+% correctness figure is not a result of this
protocol until its analysis and denominator are recovered/reproduced. FSE'18's
18% semantic-classification entry is not that error rate.

## 4. Data roles, synthetic data, and contamination

Synthetic data is allowed and valuable for finite semantic checks, operation
coverage, controlled performance factors, and boundary conditions. Publish the
generator, version, seed, finite limits, factor grid, distributions, and counts.
Use independent oracles or independently specified expected behavior; generating
expected answers with the compiler under test is not independent validation.

Distinguish at least:

| Data role | Suitable conclusion | Unsuitable inference |
|---|---|---|
| Mined patterns with observed input/usage | Behavior on the observed cohort | All engineers' intentions or workloads |
| Mined patterns with generated input | Performance/behavior on those generated texts | Natural input-frequency or end-user latency estimates |
| Authored standard/task fixtures | Conformance to the named contract | Frequency of that task in production |
| Generated IR/source/input | Controlled semantic and mechanism experiments | Real-world coverage or developer usability |
| Semantically equivalent sources generated in several languages | Shared-backend interoperability | Independent adoption by those language communities |

All existing FSE'18 profiling data is development/replication data. A newly split
copy of it is not described as an untouched holdout. The contemporary collection
has disjoint project-family development, validation and confirmatory groups,
with exact/normalized duplicate handling fixed before evaluation. Initial split
is 70/15/15 by deterministic hashing of project-family IDs and a recorded seed;
seeds and grouping rules are frozen before viewing confirmatory results. Record
overlap with historical data and remove or separately label contaminated cases.

Freeze compiler/profile identities and analysis scripts before the confirmatory
run. Repeated inspection/tuning against that group makes it development data;
record every attempt and obtain a new independent group for a new confirmatory
claim. A second corpus is a useful external-validity check. No synthetic-real
mixture is reported as one unexplained population statistic.

## 5. Claims and measurements

For safety, publish a claim-to-mechanism-to-evidence map covering admitted
language/IR scope, compile-time refusal, runtime resource enforcement, parameter
literalness, scope, captures, and built-in contracts. Separate structural audits,
finite tests, bounded proofs, general theorems and assumptions. Zero observed
failures is not a proof. Existing infallible allocation and modelled-cost gaps
are disclosed or closed for the claimed scope.

For coverage, report a complete flow: collected, decoded, extracted, valid,
supported unchanged, supported by an established translation, unsupported,
analysis-limited, implementation-missing, and infrastructure-failed. Refusal
reasons are multi-label when necessary, with a separate exclusive primary flow
classification. Publish occurrence-, pattern-, and project-level counts.
Do not call pattern acceptance “90% of tasks” without independent task labels.

For performance, match dialect/API/scope/capture and output contracts. Compare
reference versus bulk versus actually emitted native execution; report selected
profiles and fallback frequency. Include relevant current RE2, Rust meta/Pike,
and original frontend references where semantics agree. Captureless/span-only
results are not substituted for full-capture results. Separately report compile,
planning/AOT, setup/cache, matching, output conversion, code size, memory and
allocation churn. State whether compilation is amortized and caches are reused.

Use bounded benign texts with documented lengths, character sets, hit density,
candidate density and capture output. Record all source/binary hashes, compiler
and optimization flags, CPU/ISA, OS, affinity, quota/throttling, sample schedule,
warmup, and stopping rules. Randomized paired ordering/repeated independent runs
and uncertainty estimates are required; resample project/pattern clusters as
appropriate, not dependent iterations as independent projects. Publish every
eligible/ineligible and slower case, aggregate definitions and absolute times.
No target ratio or favorable-case-only stopping is permitted.

External engines are functional references and benign workload baselines. Small
resource-boundary probes exercise SafeX's own controls. This protocol adds no
third-party vulnerability reproduction or attack-generation campaign.

## 6. Artifact and publication gates

The artifact contains pinned source/releases, a dataset catalog and flow ledger,
licenses/notices, extraction and generation tools, environment/build instructions,
raw measurement tables, failure/exclusion reasons, and deterministic figure/table
generation. Keep personal data and unsupported redistribution outside it. Provide
a small authored quick-start dataset plus full retrieval instructions. A fresh
environment must reproduce selected outputs before publication.

Benchmark capability metadata and exact oracle dependency approvals must be
resolved before calling the harness qualified. Existing warehouse evidence is
not silently promoted to a clean package certificate. Zenodo may archive a
versioned artifact and an accompanying preprint, after author/citation/license
metadata and substantive claims are reviewed; this specification authorizes no
upload, DOI creation or publication. See [SAFEX30](SAFEX30-simd-frontends-implementation-plan.md)
for deliverables and issue-based implementation tracking.
