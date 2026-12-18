# Changelog -- ADJ109 VAERS seriousness: cited facts, a regulatory rulebook, CPU

## phase 2: arm A training, LLM arms pre-registered and frozen (2026-12-17, in progress)

* README 16: arm A on dev. It is worse than A0:
  * the selected cell (step 3,000 @ 0.7) has sensitivity 0.514, PPV 0.834, F1 0.636,
    against A0's 0.565, 0.917 and 0.699;
  * it is wrong on 22.8% of the answerable reports;
  * 3 of 4 expectations missed.
  * A counts-only diagnosis finds that all 50 misses on answerable reports are tagger
    recall failures, mostly hospitalisation. The likely cause is labelling flag-N mentions
    as O. Disability is the one criterion where A beats A0.
  * Replay: identical on all 5,209 dev reports. `results/2019/dev_armA.json` and
    `train_meta.json` hold counts and digests only.
* README 17 pre-registers phase 2c before any 2c code or training: flag-N criterion
  mentions are ignored in the loss instead of O. `train.py --flag-n ignore` selects it;
  the default stays arm A.
* README 17.1-17.2: phase 2c on dev (post hoc). The selected cell is step 3,000 @ 0.5:
  * sensitivity 0.637, PPV 0.698, F1 0.666;
  * the owner's bar is met on the 219 answerable reports (wrong 1.8%, abstain 0.5%);
  * replay is identical.
  * Diagnosis: 90 of 108 false positives have no lexicon mention of their criterion. A
    private audit of 30 of them found all 30 are word fragments (for example, "ized"
    inside "localized"). `results/2019/dev_arm2c.json` and `train_meta_2c.json` hold
    counts and digests only.
* README 18 pre-registers phase 2d before any 2d score: whole-word decoding, where a label
  may change only at a word boundary.
  * `ser_core.viterbi(lp, inside)` and `inside_word`, `tag(..., whole_words)`, and
    `run_a.py tag --whole-words`. The default is off and decodes exactly as before. The
    logits and their replay witness are unchanged.
  * Tests:
    * the word-byte table;
    * off-by-default equality;
    * 200 random windows, where no span starts or ends inside a word;
    * a fragment dropped while a whole word is kept, with the same logits digest.
* README 18.1-18.2: phase 2d on dev (post hoc). The selected cell is step 3,000 @ 0.5.
  * No fragment spans remain.
  * PPV rose to 0.934 (false positives fell from 108 to 15), but sensitivity fell to
    0.542 and F1 is 0.686.
  * The bar is no longer met: wrong 5.2%, abstain 3.7%.
  * Why: in all 14 answerable reports that changed, 2c's only spans of the needed
    criterion were partial words of the right word, and the hard rule dropped them.
  * Ad (A's weights): PPV 0.953, sensitivity 0.471.
  * Replay is identical, and the logits witnesses equal 2c's.
* README 19 pre-registers phase 2e before any 2e score: majority-of-word snapping. It
  also fixes which arm goes to the single test run.
  * `ser_core.majority_snap` and `tag(..., majority)`.
  * `run_a.py tag --majority-words`, which cannot be combined with `--whole-words`.
  * Tests: worked examples, partial-word merging, and a 300-case property.
* README 19.1: phase 2e on dev (post hoc). The selected cell is step 3,000 @ 0.3:
  * sensitivity 0.591, PPV 0.913, F1 0.717, the best F1 of any arm and above A0's 0.699
    (the intervals overlap);
  * no fragment spans, and replay is identical;
  * the owner's bar is not met (wrong 4.6%).
  * By the rule fixed beforehand, 2c (the only arm that meets the bar) is the primary
    learned arm for the test run. A, 2d and 2e are frozen and reported as secondary arms.
  * `results/2019/dev_arm2e.json` holds counts only.

* README 15.5 pre-registers the LLM arms before any model call:
  * B-direct: the model decides and quotes;
  * B-facts: the model only describes facts, and our rulebook decides;
  * the byte check, the sample (a seeded dev 400 plus every answerable report), the
    metrics, replay and the expectations.
* `arms/llm_ser.py` is the runner: pinned GGUFs, llama.cpp on 3 cores, greedy decoding
  under a JSON-schema grammar, per-variant `FROZEN.json` bundles, resumable by report id.
* `arms/score_llm.py` holds the sample, schemas, strict parsing, the quote byte check,
  and the raw and verified decisions.
* `arms/llm_report.py` scores finished runs: metrics on the seeded 400, the bar on
  answerable reports, and cost (with arm A on the same rows when its spans are given).
* Hardening from the security review (all findings LOW or INFO):
  * a resumed `--out` is read through `open_private`'s checked descriptor (new `"a+"`
    mode), and every record already in it must carry this model, variant and frozen
    bundle, or the run refuses to resume;
  * the scorer refuses completions that are not from the named model, variant and
    committed frozen bundle, and it parses `MODEL:VARIANT` strictly against the runner's
    own lists;
  * prompt files are read once, and those same bytes are both hashed and used;
  * the GGUF is hashed through one `O_NOFOLLOW | O_NONBLOCK` descriptor. After loading,
    and again after every completion, the path must still name the same unchanged file
    (device, inode, size, mtime, ctime). llama.cpp maps the file, so the weights are read
    from it for the whole run;
  * `parse` caps a completion at 16 KiB and treats deep nesting as invalid JSON. A corrupt
    resume file or scorer input is refused with its line number instead of a traceback.
* `arms/test_llm.py` has 24 tests and uses a fake model.
* Training is resumable. The container restarted twice during the first training run, and
  the run died at step 800 with no checkpoint.
  * Every 200 steps, `ser_core.train` saves the full state atomically to
    `{prefix}.resume.npz`: parameters, optimizer state, step, checkpoint records, the
    batch manifest digest, and a hash of the weights. The file is fsynced before the rename.
  * A restart reloads that state and replays the batch sampler to restore its random state.
    The resume is refused unless all of these hold:
    * the replayed digest matches the saved one;
    * the code hash, hyperparameters, numerics and seed match, so a different `--steps`
      cannot be spliced onto an old learning-rate schedule;
    * the step lies inside the run;
    * there is a record for exactly the checkpoints already passed. Each record's batch digest
      is re-checked during the replay, and its weights digest against the step file on disk;
    * the restored parameters and optimizer state hash to their saved value;
    * the zip is read member by member under exact names, with each header checked against
      the model before data is read. A malformed or unreadable file is refused, not raised.
  * These hashes catch corruption and mix-ups, not someone who can rewrite the scratch
    directory; that is outside the threat model, as `paths.py` already states.
  * A resumed run ends bit-identical to an uninterrupted one
    (`test_train_resume_is_bit_identical`). The save interval is not a hyperparameter and
    changes no result. The meta records `resumed`, the number of resumes.

## phase 1b: the rulebook in Adj-Lang, the equivalence test; phase 2 pre-registered (2026-12-17)

* `rulebook/seriousness.adj` holds the section-5.2 rules as Adj-Lang Horn clauses, with
  `source` and `trust` on each rule.
  * A fact is rejected by the first gate it fails. That ordering is written with
    negation as failure, and the rules are stratified.
  * The ablation is `relate gate_off(G)`.
* `adjrun/` is a small Rust program, following ADJ48's pattern. It compiles a program read
  on stdin and prints every answer to each query as sorted ground terms.
  * It fails closed on a compile error or a truncated search.
  * It has five unit tests.
  * It has its own BUILD (`cargo fmt --check`, clippy `-D warnings`, `cargo test --locked`),
    README and CHANGELOG, so the build tool discovers it. CI's orphan-crate check refused a
    Cargo.toml with no BUILD. `cargo fmt` rewrapped two lines; behaviour is unchanged.
* `rulebook/equivalence.py` runs Python against Adj-Lang on the same cases:
  * every fact under all 32 gate subsets;
  * every pair of facts;
  * 20,000 seeded triples;
  * a negative control: a broken timing rule that the test must catch.
  * `test_equivalence.py` covers the harness with a fake runner.
  * Results are in README section 14.
* Section 5.3 asked for every triple. Triples are sampled instead (64.8 M exist), with the
  reasoning given in README 14.2.
* Phase 2 is pre-registered in README section 15, before training: arm A's labels, the
  grid, the selection rule and the expectations.
* `extractor/ser_core.py` is ADJ107's tagger with a 13-label head: verified spans are
  B/I, negative spans are O, unknown spans are ignored, and Viterbi is constrained by
  criterion.
* `extractor/train.py` and `extractor/run_a.py` (`tag` and `eval`) are added, with their
  tests.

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
