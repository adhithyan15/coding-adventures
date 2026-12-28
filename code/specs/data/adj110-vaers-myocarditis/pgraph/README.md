# pgraph -- provenance graphs, the Python reference (PG-1 to PG-3, PG-1.1)

This is the Python reference of [ADJ-PROVENANCE-GRAPH](../../../ADJ-PROVENANCE-GRAPH.md),
built in stage PG-1. Since PG-3 the Rust crate
[`adj-provenance-graph`](../../../../packages/rust/adj-provenance-graph/) (and its `pgraph`
executable) is the primary implementation. This directory stays as the independent second
implementation, checked against it by `pg3_crosscheck.py`. A change to the format is made
in both in the same PR, with the cross-check rerun.

A
provenance graph (PG) is a graph over one document's bytes. Each node is a mention, a
value, a sentence or a section, and each edge is a relation between them. Every node and edge
points back into the document by byte offsets, so every step of an answer can cite the
bytes it came from.

* A **simple fact** is the flattest graph: `Document -> Sentence -> Fact`.
* **Specialised text** adds value nodes (`0.04 ng/mL`) and typed edges (`result_of`).
  The format does not change.
* **A document of several fields** (ADJ110 5.3: a VAERS report's narrative, lab data,
  history and current illness, each under a header line) adds one level (PG-1.1):
  `Document -> Section -> Sentence -> Fact`. A `Section`'s span is its field's bytes;
  the header lines belong to no node, so V9 counts them. A graph uses Sections
  throughout or not at all, and no two Sections overlap (V4).

The extractor only points at bytes. The rulebook reasons over the graph, and the
constraint solver does the arithmetic.

## Modules

| Module | What it does |
|---|---|
| `pg.py` | The records (`Node`, `Edge`, `Graph`), the task `Schema` and `Limits`. `dumps` writes the canonical PG-JSON. `loads` reads untrusted PG-JSON, checking size and nesting depth before parsing. |
| `values.py` | The deterministic value reader: quantities with a unit table, dates and durations. Magnitudes stay exact decimal strings. |
| `verify.py` | The fail-closed verifier, checks V0 to V10. It reports every failure at once. Only a passing graph becomes `Verified`. |
| `lower.py` | Turns a `Verified` graph into Adj-Lang facts (`node/6`, `value/3`, `edge/6`). `cite` maps ids back to spans. |
| `adj109_view.py`, `adj109_view.adj` | ADJ109's flat `fact/7` records as graphs and back. The same view is written in Python and in Adj-Lang, so ADJ109's rulebook runs unchanged on graphs. |
| `pg2_equivalence.py` | PG-2: ADJ109's decisions through the graph path equal the flat path. |
| `gen_schemas.py`, `schemas/*.json` | PG-3: each task schema (ADJ109's, ADJ110's) written once as JSON by `Schema.to_json`. Both implementations read these files. `--check` fails if a file is stale. |
| `pg3_crosscheck.py` | PG-3: the Rust `pgraph` against this reference on a seeded synthetic corpus (below). |

## Using it

```python
import pg, verify, lower, adj109_view as A

g = A.from_flat(doc_bytes, adj109_facts, sentence_of)   # or an extractor's graph
report = verify.verify(pg.dumps(g), doc_bytes, A.SCHEMA)
if report.ok:
    lines = lower.lower(report.verified, "c0")           # relate node(c0, n2, death, ...)
    facts = A.view(report.verified)                       # ADJ109 fact dicts
else:
    print(report.failures)                                # e.g. V2: node n6 cuts a word
```

The verifier takes the document and the graph as bytes. The schema and the value reader
are injected. Nothing here touches the filesystem, the network or the clock.

## PG-3: the cross-check

```bash
python3 -I pgraph/pg3_crosscheck.py --build --out results/pg3_crosscheck.json
```

`--build` runs `cargo build --release` twice: the real `pgraph`, and a negative control
built with `--features control-skip-v5`, which never reports V5. (Or pass `--pgraph` and
`--control` for binaries built already.) The script generates a seeded corpus over
synthetic documents (no VAERS text): half valid graphs under the two task schemas, half
the same graphs with one mutation each, aimed at one check from V0 to V10. Python runs
in process and Rust through `pgraph batch`. Per graph they must agree on the failure-code
set, the V9 measure, the canonical rewrite of every parseable graph, and, for a valid
graph, the canonical bytes, the digest, the lowered facts and the `cmp` facts. The
control must disagree. The script exits 0 only if both hold.

Under ADJ110's schema half the documents are sectioned (PG-1.1), in the ADJ110 5.3
header layout, and seven of the classes break Sections: a Section outside its Document
(V4) or past the end of `D` (V1), a Sentence across two Sections, sectioned and
unsectioned Sentences mixed, overlapping Sections, a Section in a Section (all V4), and a
Section type outside the schema (V5).

`results/pg3_crosscheck.json` holds counts only:

* the default corpus has 24,012 graphs and 105 mutation classes (98 before PG-1.1);
* Rust agrees on all 24,012, including 697,105 lowered lines and 4,696 `cmp` lines;
* the control disagrees on 1,242 (1,246 before PG-1.1).

Timings are printed rather than written. On one core, for the PG-3 corpus, Python ran
761 graphs/s and Rust 4,836 graphs/s. The PG-1.1 corpus is denser (sectioned documents
are longer), and on a machine with its other cores busy Python ran 406 graphs/s and Rust
2,597. The report also counts how often Python did report each aimed-at check
(`aimed_check_fired`), which is 100% for every check.

## Tests

```bash
python3 -m pytest -q pgraph/test_pgraph.py
```

```bash
ADJRUN=/path/to/adjrun python3 -m pytest -q pgraph/test_pgraph.py
```

The second command also runs the Adj-Lang view through the real engine. Build `adjrun`
from `../adj109-vaers-seriousness/adjrun`.

`test_pgraph.py` has 190 tests and every check from V0 to V10 has a negative control,
as does every Section rule (PG-1.1). Where a break is clean, the test requires that
*only* that check fires, which shows the checks are independent. `test_pg2.py` has 11
and `test_pg3.py` has 227. The last runs the
cross-check end to end too when `PGRAPH` and `PGRAPH_CONTROL` name the two Rust builds.
The reference modules (`pg`, `values`, `verify`, `lower`, `adj109_view`) are at 99 to 100%
line coverage. Lint with `ruff check pgraph`, which finds `pgraph/ruff.toml` itself. Passing
`--config` changes how ruff groups the imports, depending on the directory it runs from.

## Privacy

PG-JSON contains offsets, ids, closed-vocabulary words and parsed values, never free
document text. **It is still sensitive.** The parsed values come from the document:
dates such as a vaccination or admission date, which are identifiers under HIPAA, and lab
magnitudes. A graph of a VAERS narrative is per-report output. It is written through
ADJ109's `open_private` and never committed.
