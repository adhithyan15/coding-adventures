## PG-3: the Rust implementation becomes the primary one (2026-12-18)

* New crate `code/packages/rust/adj-provenance-graph` (library `adj_provenance_graph`,
  executable `pgraph`). It ports `pg.py`, `values.py`, `verify.py`, `lower.py` and
  `rulebook/compare.py` module by module. See its README and CHANGELOG.
* Schema files: `Schema.to_json` and a strict `Schema.from_json`. New `gen_schemas.py`
  writes `schemas/adj109.json` and `schemas/adj110.json`, which both implementations read.
  A test checks each file against its Python definition both ways.
* Rules pinned down in the reference while porting. Each is now the same in both
  implementations:
  * an integer outside the signed 64-bit range is V8, not an unbounded Python int;
  * a string with a lone surrogate (`\ud800`) is V8. A surrogate pair is fine;
  * ids are ordered by their ASCII digits only (`id_number`). Before, `int()` also
    accepted signs, spaces, underscores and non-ASCII digits. An id with no number has
    no canonical form, which is V10.
* Bug fixed in both: `compare.lower_cmp` did not check the document atom, so an atom
  such as `c0), evil(x` was spliced into the Adj-Lang program. It is now refused, as
  `lower` already refused it.
* New `pgraph/pg3_crosscheck.py` and `results/pg3_crosscheck.json` (counts only):
  * the corpus is seeded and synthetic: 24,012 graphs over both schemas, 12,000 valid
    and 12,012 with one mutation each;
  * the 98 mutation classes cover V0 to V10, every value shape and both schemas;
  * Rust agrees with Python on all 24,012: failure codes, V9 measure, canonical
    rewrite, canonical bytes, digest, 496,987 lowered lines and 2,806 `cmp` lines;
  * the negative control (`--features control-skip-v5`) disagrees on 1,246;
  * every aimed-at check fired on every case meant to trigger it;
  * one core: Python 761 graphs/s, Rust 4,836 graphs/s (printed, not written).
* `pgraph/test_pg3.py`: 210 tests (one needs the two Rust builds). `test_pgraph.py`
  gained 42 tests for the pinned rules and the schema files. `rulebook/test_rulebook.py`
  gained the atom check.
* Speed and agreement on the private ADJ109 dev graphs (spec 10.1 "Speed"; timings only):
  * Rust agrees with Python on all 5,209 graphs;
  * on one core, Python does 7,172 graphs/s and Rust (`pgraph batch`) 36,576.
* PG-2 reruns byte-identical after the tightened reference rules (5,209/5,209).
* Security review fixes, made in both implementations (spec 10.1 "As built"):
  * `lower.py` and `compare.lower_cmp` check every token they write against its slot's
    whitelist, so they no longer rely on V5;
  * `Schema` refuses empty, repeated and overlapping functional groups, and caps type
    words at 4,096, relations at 1,024, pairs at 65,536 and groups at 64. V5 counts
    single-valued edges in one walk over the edges;
  * `check_graph` keeps 64 messages per check, plus a summary.

  The tests are new in `test_pgraph.py` (23) and `rulebook/test_rulebook.py` (3).
  The cross-check still agrees on 24,012 of 24,012. The control now disagrees on
  `lowered` for 524 graphs, not 806, and its total stays at 1,246.

