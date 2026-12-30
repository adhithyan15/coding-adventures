# PAPERS00: Exokernel application-controlled cache study

## Historical record and rights boundary

Dawson R. Engler, M. Frans Kaashoek and James O'Toole Jr., “Exokernel: An
Operating System Architecture for Application-Level Resource Management,”
SOSP 1995, pp. 251–266, DOI `10.1145/224056.224076`. The exact MIT-hosted
copy used to verify the §2.1 locator is identified by 188,342 bytes and
SHA-256 `1f7d1ab466e0c7041b25083628637b61a65400a1b9834c82ab38d28ccbc8a0e9`.
Its §2.1, PDF sheet 2, discusses fixed LRU and application reference-pattern
knowledge. The original copy remains citation-only: no paper bytes, PDF, OCR,
quotation, or source-derived byte anchor belongs in the corpus or experiment.

Cao, Felten and Li's 1994 application-controlled file cache is prior art
cited by the paper. Linux `POSIX_FADV_NOREUSE` is a conceptual comparison for
replacement hints. The model below defines a local admission hint only; it
does not claim Linux API conformance or novelty. The wider library-OS topic is
tracked separately in #20859.

## Fixed synthetic experiment

Serve immutable synthetic pages from an in-process byte map. Each page has a
fixed length and content derived only from its one-letter page identity. Run
four fixed traces at capacities 2, 3 and 4, starting empty, under two policies.
Square brackets mark an application's no-admit hint on that access.

| Trace | LRU misses (2/3/4) | No-admit misses (2/3/4) |
|---|---:|---:|
| `ABC[DEFG]ABC` | 10 / 10 / 10 | 10 / 7 / 7 |
| `ABC[DEDEDE]` | 5 / 5 / 5 | 9 / 9 / 9 |
| `ABCDEFGABC` | 10 / 10 / 10 | 10 / 10 / 10 |
| `AB[A]CB` | 4 / 3 / 3 | 4 / 3 / 3 |

Both policies promote every hit, including a hinted hit. Both policies admit
an unhinted miss, evicting the resident with the least recent touch when
full. Ordinary LRU also admits a hinted miss. The application policy serves a
hinted miss from backing bytes and does not admit it. It counts hits, misses,
fills, evictions and hint decisions. A reference is a single fixed-size page
read; there is no partial-read behavior.

The matrix has four traces × three capacities × two policies: 24 runs and
204 per-access observations. Each observation includes the requested page,
hint status, hit/miss decision, returned-byte digest, pre/post residency and
ordering, fill and victim, and the policy decision. An independent oracle
computes recency from last-touch ranks and expected returned bytes directly
from the fixed backing map. It does not call the cache transition code or
derive its expected state from model output.

## Discriminating controls and claims

At capacity 3 on `ABC[DEFG]ABC`, LRU misses 10 times and the hinted policy
misses 7 times: three saved misses. At capacity 2 on that scan, both miss 10
times. At capacity 2 on `ABC[DEDEDE]`, LRU misses 5 times while the hinted
policy misses 9 times: stale hints add four misses. The positive saving is not
universal evidence that the policy never harms reuse; the separate harmful
trace refutes that claim. ADJ replay status is recorded separately from the
truth of the claim.
Across all 12 configurations per policy (102 accesses apiece), the fixed
matrix has 85 LRU misses, fills 85 pages and evicts 50; the hinted policy has
91 misses, fills 61 pages, evicts 28 and bypasses 30 tagged misses. In the
capacity-2 scan tie, both policies miss 10 times, while the hinted policy uses
four fewer fills and evictions. These are totals for these four traces only.

Two controls exercise the byte and recency oracles. First, in the capacity-3
scan, drop only the bytes returned for its first hinted `D` miss while
preserving the modeled bypass and cache state. The independent literal `D`
payload comparison must fail. Second, in capacity-2 `AB[A]CB`, skip promotion
on the tagged `A` hit. Correct recency is `B,A`, so `C` evicts `B` and the
final `B` is a miss. The mutant leaves `A,B`, evicts `A`, and falsely reports
the final `B` as a hit even though its bytes still match.

This is a bounded deterministic accounting study, not an operating-system
implementation or performance benchmark. It measures reference outcomes and
modeled cache decisions only. It makes no claim about latency, physical I/O,
concurrency, persistence, kernel contracts, or general workload performance.

## Reproducibility contract

The implementation must emit a canonical JSON report and one SHA-256-named
snapshot of exactly those report bytes. ADJ dictionary, rulebook and query
are regenerated from the validated report. The consumer checks exact report
schema, typed values, trace/capacity/policy identities, all per-access oracle
results, named claim witnesses and the report-to-snapshot byte identity.
`--check` verifies the report, snapshot and ADJ outputs without writing.
Public generator and checker output is confined beneath the repository's
trusted code root, uses the shared no-follow atomic I/O helper and preserves
unrelated files.

The citation record is metadata-only. The report records only synthetic
page identities and payload digests. It includes no historical source
content. Tests retain the existing wrong-geometry ADJ verifier regression and
exercise a shifted report-byte pin and sensitive explain redaction.
