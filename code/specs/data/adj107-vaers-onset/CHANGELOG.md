# Changelog -- ADJ107 VAERS onset evidence

## phase 1: builder, labels, audit (2026-12-17)

* `feasibility/`: the two section-3 scripts, byte-identical to their pinned digests; they
  reproduce `results/2019/feasibility.json` and `interval_agreement.txt` exactly.
* `builder/onset.py`: interval grammar G2 (`[lo, hi]` days; less-than, ranges, decimal
  guard), context filter v2, `NUMDAYS` validation, `onset_interval` labels, arm A0, date
  labels. `builder/groups.py`: identical + MinHash/LSH near-duplicate grouping, versions of
  one report grouped, salted split. `builder/build.py`: digest- and size-checked zip reader;
  writes local records and committed counts; never scores test. `builder/audit.py`:
  stratified sampler (seed committed first), A0-error sampler, Wilson tally.
  `builder/test_builder.py`: 70 tests, 98% branch coverage of the builder.
* Results (2019): 5,296 labels (train 4,235 / dev 506 / test 555); 47,303 groups. Audit
  round 1 (filter v1) failed the gate (0.822); round 2 (v2) passed (0.886); round 3 (G2's
  changed labels) passed (0.902). A0 on dev: 545 right / 121 wrong / 3,267 abstain.
  A0-error diagnostic: 24% of sampled A0 wrongs are oracle disagreements.
* README: status, 3.6-3.7, 4.5-4.7, 5.4, 6.2b, 6.7 (adjudicated wrongs, pre-registered
  before any arm ran), 9, 11 (divergences, including that A0 test counts were printed
  twice by the builder and not used).

## phase 0: spec (2026-12-17)

* README.md: question; data source, terms and manual acquisition (the site's CDN refuses
  automated requests; no workaround); MedDRA caveat; privacy and commit policy (no
  narrative text, IDs or per-report labels committed); 2019 feasibility counts (provisional,
  script digests pinned); `onset_interval` labels verified against `NUMDAYS` with an
  onset-context filter from a 30-label audit; pre-registered 200-label precision gate;
  grouped, salted split; arms (extractor, rule baseline, Qwen3-8B, Phi-4-mini, majority);
  LLM cost budget; metrics, success criteria and freeze; phases.
