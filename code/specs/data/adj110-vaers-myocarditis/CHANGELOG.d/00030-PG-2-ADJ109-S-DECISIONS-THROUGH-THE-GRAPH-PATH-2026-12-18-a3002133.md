## PG-2: ADJ109's decisions through the graph path (2026-12-18)

* New `pgraph/pg2_equivalence.py`. Every ADJ109 dev report goes:
  1. from flat facts to a graph (`from_flat`, with ADJ109's sentence segmenter);
  2. to PG-JSON;
  3. through verify, V0 to V10;
  4. then through both the Python view and `decide()`, and the Adj-Lang path (lowering,
     plus the view rules, plus the unchanged `seriousness.adj` in the real `adjrun`).
  All three decisions are compared: output, criteria met, and rejection reasons.
* Results (`results/pg2_equivalence.json`, counts and digests only):
  * 5,209 of 5,209 graphs verified, covering 1,307 facts;
  * both paths agree with the flat path on 5,209 of 5,209 reports;
  * negative controls (a view that reads `Denied` as affirmed, in Python and in
    Adj-Lang) found 38 mismatches each;
  * 5,169 graphs are flat trees, and 40 carry attribute edges: 88 `Before`, 16
    `about_subject`, 2 `in_setting`;
  * every attribute cue was located in its sentence, so all 106 attribute edges are
    `extracted`;
  * a rerun on the committed code gave byte-identical results, including the combined
    graph digest.
* `pgraph/test_pg2.py`: 11 tests for offsets, cue location and the per-report graph,
  plus a fixture run through `adjrun` when `ADJRUN` is set.

