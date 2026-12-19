# pgraph -- provenance graphs, the Python reference (PG-1)

This is stage PG-1 of [ADJ-PROVENANCE-GRAPH](../../../ADJ-PROVENANCE-GRAPH.md). A
provenance graph (PG) is a graph over one document's bytes. Each node is a mention, a
value or a sentence, and each edge is a relation between them. Every node and edge
points back into the document by byte offsets, so every step of an answer can cite the
bytes it came from.

* A **simple fact** is the flattest graph: `Document -> Sentence -> Fact`.
* **Specialised text** adds value nodes (`0.04 ng/mL`) and typed edges (`result_of`).
  The format does not change.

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

## Tests

```bash
python3 -m pytest -q pgraph/test_pgraph.py
```

```bash
ADJRUN=/path/to/adjrun python3 -m pytest -q pgraph/test_pgraph.py
```

The second command also runs the Adj-Lang view through the real engine. Build `adjrun`
from `../adj109-vaers-seriousness/adjrun`.

There are 102 tests at 99% line coverage, and every check from V0 to V10 has a negative
control. Where a break is clean, the test requires that *only* that check fires, which
shows the checks are independent. Lint with
`ruff check --config pgraph/ruff.toml pgraph`.

## Privacy

PG-JSON contains offsets, ids, closed-vocabulary words and parsed values, never free
document text. **It is still sensitive.** The parsed values come from the document:
dates such as a vaccination or admission date, which are identifiers under HIPAA, and lab
magnitudes. A graph of a VAERS narrative is per-report output. It is written through
ADJ109's `open_private` and never committed.
