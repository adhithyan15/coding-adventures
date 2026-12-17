# Changelog -- ADJ109 VAERS seriousness: cited facts, a regulatory rulebook, CPU

## phase 1a: builder, lexicon, cue rules, Python rulebook, A0 and K on dev (2026-12-17)

* `builder/build.py` joins the 2019 outcome flags (`2019VAERSDATA.csv`, pinned by sha256)
  to ADJ107's report rows and split (pinned by sha256). It writes per-report rows only via
  `paths.open_private`, outside the repository, plus counts.
* `facts/lexicon.py` holds the closed kind vocabulary and its patterns, mined on train.
* `facts/cues.py` holds the cue rules:
  * NegEx-style negation and uncertainty windows, clipped at clause stops;
  * pseudo-negation and simile cues;
  * subject cues (kin, another patient);
  * timing cues (history phrases, "ago", a year before vaccination);
  * the ER and observation setting;
  * the legal-claim cue.
* `facts/extract.py`: facts with byte spans over the shown 2,000-byte cut, and arm K.
* `rulebook/seriousness.py`: the section-5.2 rules as gates, with a derivation (criteria
  with spans, rejected facts with the gate that rejected them), typed abstention and
  ablation switches.
* `evaluate.py`:
  * `arms`: K, A0, M, the per-gate ablation and A0 with no rules. It reports sensitivity,
    PPV, F1 and specificity with Wilson intervals, per criterion, the owner's bar and
    rejection counts.
  * `audit`: the precision-audit sheet, private.
  * `scale`: the whole year twice, with wall time, peak RSS, replay digest and the byte
    check. The clock and the RSS probe are injected.
* `test_seriousness.py`: 50 tests, 99% branch coverage.
* Results: `results/2019/dev_arms_p1.json` and `results/2019/scale_a0.json` (counts and
  digests only), written up in README section 13.
  * On dev, A0 reaches PPV 0.917 against K's 0.809, at sensitivity 0.565 against 0.583.
  * A0 processes all 50,742 reports of 2019 in 10.4 s on one core. Replay is
    byte-identical, and 3,079 of 3,079 cited spans pass the byte check.
  * Two expectations were missed (K's operating point, and the +15-point PPV gain), and the
    audit gate passes only under the as-reported reading of legal-claim lists. Both are
    stated.
* **Divergence from the spec:**
  * Phase 1 pins the extracted CSV and ADJ107's `reports.jsonl`, not the zip, which is no
    longer on disk.
  * The Adj-Lang rulebook and its equivalence test (5.3) move to phase 1b.
  * Phase-2 training excludes claim-cued spans (13.5).

## phase 0: spec (2026-12-17)

* README: why (results at scale, scored by structured flags, no clinician needed), the
  pipeline (extractor -> facts with polarity, subject, timing -> seriousness rulebook ->
  serious / not serious / insufficient evidence with a derivation tree), 2019 feasibility
  counts, ADJ107's split, the fact vocabulary and rules, two rulebook implementations,
  labels (flags, verified and negative spans, answerable reports, the imperfect oracle),
  arms (A, A0, keyword K, B-direct, B-facts, M) with a rule ablation, metrics, freeze,
  phases, where clinicians come in, and expectations.
