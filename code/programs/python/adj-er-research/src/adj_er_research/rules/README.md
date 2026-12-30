# Synthetic ER rulebook

This experiment tests whether extracted observations can be combined and traced to their source spans. The label names are research hypotheses. They carry no probability, priority or clinical recommendation. Never use these rules to assess real patients. The patterns are deliberately incomplete and unvalidated. An empty result cannot exclude any condition.

## Run

Use the official Rust `adj-lang-cli` built from commit `153ddb14f32e057d6f71bb45a67d33c54ace94c4`. From this directory, run `python3 check_rules.py /absolute/path/to/adj-lang-cli` to exercise 35 cases, including each two-fact path, mixed branches, omitted fields, contradictions and explicit uncertainty.

For one synthetic patient and episode, concatenate `er.adj`, newline-separated facts, then `queries.adj` and pass that single program path to the CLI. For example, given the ASCII note `Low glucose. Confusion.`, use zero-based half-open byte offsets.

```adj
relate finding(glucose, low) source "f0" locator "bytes=0:11" trust inferred
relate finding(confusion, present) source "f1" locator "bytes=13:22" trust inferred
```

This gives `possible_hypoglycemia`, `missing_sweating` and `document_sweating`. Read `recall[].answers[].bindings` for H, U and F respectively. Keep every proof but count each distinct label once. The same label can have several supporting paths. The CLI's default rule trust describes the program's premises only. It conveys no clinical validation.

The caller must restrict inputs to the ten fields below and the stated vocabulary, preserve opposing extractions, and exclude family history, remote episodes and unrelated mentions. Each program must contain only one case. Any extraction or attribution error can change the results.

## Sources and experimental choices

| Rules | Required positive observations | Source for the observations |
| --- | --- | --- |
| H1–H2 | Low glucose plus confusion or sweating | [CDC, Low Blood Sugar](https://www.cdc.gov/diabetes/about/low-blood-sugar-hypoglycemia.html) |
| S1–S2 | Sudden onset plus unilateral weakness or speech change | [CDC, Signs and Symptoms of Stroke](https://www.cdc.gov/stroke/signs-symptoms/index.html) |
| A1–A3 | Chest pressure plus dyspnea, sweating or a concerning ECG | [American Heart Association, Acute Coronary Syndrome](https://www.heart.org/en/health-topics/heart-attack/about-heart-attacks/acute-coronary-syndrome) |

The sources describe symptoms and the role of ECG in assessment. The study authors chose the conjunctions, categorical measurement labels, conflict handling and documentation prompts. No rule interprets a raw glucose number or ECG waveform. In particular, `concerning` is a synthetic input flag with no defined ECG criteria. `last_known_well` records whether timing information was documented and has no role in deriving a hypothesis. The rulebook cannot link observations to distinct times within a note.

## Evidence semantics

Use `present` or `absent` except for glucose (`low` or `not_low`) and ECG (`concerning` or `nonconcerning`). Each field also admits `uncertain`. Only the first value of each pair supports a pathway, provided neither the opposing value nor explicit uncertainty was extracted for that field. An independent pathway may still fire.

* Explicit uncertainty produces `uncertain_<field>`. Opposing definite values produce `conflicting_<field>`. Either requests `clarify_<field>`.
* A relevant cue below plus no extracted value for the corresponding field produces `missing_<field>` and `document_<field>`. ADJ's `not finding(field, $Value)` checks only the supplied facts. A missing extraction may reflect model error. A documented negative satisfies the documentation check.
* Empty input yields no answers. Prompts request documentation only. A positive cue can request additional context even after another pair already supports a hypothesis.

| Supported cue | Fields checked for missing documentation |
| --- | --- |
| chest_pressure | dyspnea, sweating, ecg |
| dyspnea or ecg | chest_pressure |
| confusion | glucose |
| sweating | glucose, chest_pressure |
| glucose | confusion, sweating |
| unilateral_weakness | speech_change, sudden_onset, last_known_well |
| speech_change | unilateral_weakness, sudden_onset, last_known_well |
| sudden_onset | unilateral_weakness, speech_change |

## Offline interpreter stress test

Run `python3 stress.py /absolute/path/to/adj-lang-cli` here. An independent Python oracle encodes the tables above without reading ADJ rules. It checks eight uniform evidence states, 40 single-field changes to an all-positive case, and 24 seeded sparse or mixed cases. Each runs in both fact orders with fixed source identifiers. For every query the test compares the multiset of labels and exact supporting citations (source, byte locator and trust), including multiple proofs for the same answer. It also checks each fact step against the cited observation.

The pinned CLI matched all 144 executions, covering 480 hypothesis, 462 uncertainty and 462 follow-up proofs across both orders. This exercises supplied facts only. It does not evaluate extraction quality or clinical validity. A future mismatch requires checking the oracle and rulebook before attributing it to the interpreter.
