# PAPERS00: Mach (1986) send-time message snapshot experiment

This specification defines a synthetic deterministic comparison inspired by
Accetta et al., *Mach: A New Kernel Foundation for UNIX Development*. It
models one bounded message and two sender/receiver write schedules. It is not
a Mach kernel implementation, a historical replication, or a throughput
measurement.

## Edition and rights boundary

The bibliographic identity is Accetta, Baron, Bolosky, Golub, Rashid,
Tevanian, and Young, “Mach: A New Kernel Foundation for UNIX Development,”
USENIX Association, *Summer Conference Proceedings, Atlanta*, June 9–13,
1986, pp. 93–112. Use the first-page and proceedings scans only to confirm
byline and pagination. The proceedings verso reserves the collective work to
USENIX and individual papers to authors or employers; the catalog's
public-domain field does not resolve the reservation. Keep citation metadata
only. No scan, OCR, extracted text, quotation, figure, historical claim pin,
or transformed paper content may enter the repository, CAS, experiment
snapshot, or Adj evidence.

The temporary mapping and private-write discussion in §6, and the Matchmaker
RPC stub discussion in §6.1, are historical design descriptions. Keep the
paper's reported VM results separate: those measurements do not measure this
experiment. The paper's reference to Accent is prior-art context, not a claim
that this fixture proves descent or equivalence. Compare later practice with
Apple's VM documentation and one pinned XNU revision containing
`ipc_kmsg_copyin_ool_descriptor`; record exact inspected identities and
scope. Do not generalize from that function to every Mach message.

## Model boundary and event order

The message length is exactly 16,384 bytes and is aligned at offset zero. Its
initial byte at offset `i` is `i % 251`. There are two byte owners, sender A
and receiver B, and one queued message view. The event order is fixed:

1. A posts the message. The receiver-visible contents must be a frozen copy
   of the send-time bytes.
2. A performs its listed writes while the message is queued.
3. B receives the queued view.
4. B performs its listed writes.

Both policies must preserve the send-time message value. The eager baseline
copies all 16,384 payload bytes at post. The copy-on-write policy initially
shares the sender's pages with the queued message view; its first write to a
page that is still shared copies that page, after which the writer owns its
copy. On delivery the queued view transfers to B. A later B write copies only
if that page is still shared with A. The first writer to a page therefore
splits it at most once in this two-owner model. This is the model assumption,
not a description of every operating system's page tables or Mach IPC path.

Use deterministic write tags: A's write at index `j` uses byte `0xa0 + j`,
and B's write at index `j` uses byte `0xc0 + j`. Repeated writes to one offset
are separate application writes but must not count as multiple page splits.
The sender's final bytes and B's received-and-mutated bytes are checked after
every event against independent flat byte arrays. The oracle keeps a separate
immutable flat send-time message; it may not call the model's page accounting
or read model output to derive expected bytes.

## Fixed 18-case matrix

Cross page sizes `(1024, 4096, 16384)` with these six exact `(A offsets, B
offsets)` schedules. The dense B schedule is the sixteen offsets
`range(0, 16384, 1024)`.

| Case | A offsets | B offsets |
| --- | --- | --- |
| empty | `[]` | `[]` |
| A first byte | `[0]` | `[]` |
| B first byte | `[]` | `[0]` |
| repeated shared page | `[0, 0]` | `[0]` |
| page boundary | `[4095]` | `[4096]` |
| dense B writes | `[]` | `0, 1024, ..., 15360` |

For page size `P`, the initial shared-page count is `N = 16384 / P`. The
independent split count is `S = cardinality({offset // P for each A or B
write})`. The report records `N`, `S`, eager and COW payload bytes copied, and
peak live payload page frames for both policies. Test-oracle copies and
application writes are excluded from these policy counters. Peak live frames
are unique modeled payload pages: eager begins with two full page sets (`2N`);
COW begins with one shared set and adds one frame per distinct split (`N+S`).

Expected matrix invariants:

* The repeated `[0, 0]`/`[0]` schedule has `S = 1` for every page size.
* The boundary schedule has `S = 2` at 1,024 and 4,096 bytes, and `S = 1`
  at 16,384 bytes. At 4,096-byte pages, eager copies 16,384 bytes and COW
  copies 8,192.
* Dense B writes have `S = N` and both policies copy 16,384 payload bytes
  for every page size. This is the required no-copy-saving counterexample.
* Every receiver view equals the frozen send-time bytes plus B's own writes;
  A's writes never leak into it. Both final owner arrays must match their
  independent byte-oracle values exactly.

The strict modeled win condition is

```text
(16384 - S * page_size) * cost_per_byte
    > N * extra_mapping_cost + S * split_cost
```

The experiment reports the formula and each row's copy-byte saving. The fixed
illustrative scenario uses one synthetic cost unit per payload byte, one per
initially shared page mapping, and one per split page. These are explicitly
synthetic assumptions, not measurements. Dense writes tie on payload bytes and
cannot win when either overhead is positive; a result is not described as
universally faster. No timers, machine-specific values, kernel calls, or
real-storage/network operations are permitted.

## Original synthetic evidence and Adj controls

Generate one deterministic UTF-8 JSON report with all 18 rows and complete
event-oracle results. Re-running at separate temporary output locations must
produce byte-identical bytes. Store only these original experiment bytes in
`code/specs/data/papers/experiments/mach-1986/`, addressed by their exact
SHA-256 with unique half-open ranges. The bibliography remains a separate
citation-only record.

The generated dictionary, rulebook, and query pin only the synthetic report.
Use distinct identities for citation, input schedule, policy, observed row,
and derived result. Include a narrow boundary claim that derives
`16384 - 8192 = 8192` saved payload bytes at 4,096-byte pages, then a
deliberately overgeneralized “COW saves bytes in every case” answer. The
narrow answer must replay and match the independent row oracle. The broad
answer may replay from the sparse row but must fail the independent dense-row
semantic check, whose expected copy-byte saving is zero. Keep replay verdict
and conclusion correctness as separate fields.

Mirror the RPC CLI E2E controls: assert ordered evidence, exact arithmetic,
cited rule and replayed query identities from the same report bytes as the
addressed snapshot; shift one pin and require localized first-failure
reporting; exercise a sensitive sentinel through existing redaction controls
and assert it is absent from emitted trace JSON. Do not add a new redaction
policy or retain protected source text.

## Verification budget

Use repository Python `test-bootstrap`; no third-party test runner. The
focused model suite checks all 18 cases, all event-level byte comparisons,
independent `N`/`S` counts, dense and boundary counterexamples, exact report
bytes, and snapshot/digest consistency. The Rust Adj E2E checks the trace and
negative controls. Run the generator twice byte-identically, generated Adj
freshness check, this new E2E, the Turing 39-span E2E/renderer check, Actor
experiment tests, and existing RPC tests/E2E. No release or PR until the
reviewed exact tree and CI-S19 gate are confirmed.
