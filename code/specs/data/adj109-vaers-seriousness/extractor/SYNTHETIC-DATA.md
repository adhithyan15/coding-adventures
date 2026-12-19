# Synthetic gold data for the cited-inference extractor

Status: design for the next extractor generation. The generator in
`synth_gen.py` implements slice 1 of this design. Nothing here changes
arm A, A0, or any recorded result.

## 1. The job (owner framing)

One local model, one job: **read messy input, attempt inferences from
it, and cite the exact bytes that made it infer each thing.** It is not
a general-purpose model. Everything after it — verification, reasoning,
validation — is deterministic code on CPU.

```
messy bytes
  │  model: proposes inferences, each with byte citations    (neural)
  ▼
inferences: kind + attributes + [(start, end), ...] spans
  │  verifier: spans slice to real bytes, closed vocabulary,
  │  every attribute carries its own cue citation           (deterministic)
  ▼
rulebook: reasons over verified inferences only             (deterministic)
```

An inference with no citation, a citation that does not slice, or an
attribute with no cited cue is refused before reasoning starts. The
model may abstain; abstention is an output, not a failure.

## 2. Why synthetic data

Arm A's labels come from the same lexicon and cue rules the model is
compared against, filtered by reporter flags. That caps what training
can prove: the model learns the hand-written filter. Synthetic data
breaks the circle because **gold is known by construction**: the
generator composes a narrative from parts it chose, so it records the
exact byte span of every part as it writes. No lexicon, no cues, and no
flags decide the label; the composition does.

Synthetic data also covers the cases real data is too sparse to teach:
negated criteria, another person's outcome, outcomes before the event,
hypothetical outcomes, and criterion words used in instructions or
questions. On the 2019 dev cells, death (18 rows) and disability
(9 rows) are too few to learn or even to measure well.

## 3. What one record contains

```json
{
  "text": "...the full narrative as one string...",
  "inferences": [
    {
      "kind": "hospitalised",
      "polarity": "affirmed",
      "subject": "patient",
      "timing": "after_event",
      "criterion_span": [byte_start, byte_end],
      "cue_spans": {"polarity": [...], "subject": [...], "timing": [...]}
    }
  ],
  "seed": 1234,
  "recipe": ["noise", "criterion:hospitalised:affirmed:patient:after_event", "noise"]
}
```

All spans are **byte** offsets into the UTF-8 encoding of `text`, the
same convention as `ser_core.py`. The generator tracks a byte cursor
while composing, so offsets are exact even with non-ASCII text. The
`recipe` makes every record reproducible and debuggable.

Attribute values are closed sets, matching what the cue rules and the
rulebook already use:

- `polarity`: `affirmed`, `negated`, `uncertain`
- `subject`: `patient`, `other_person`
- `timing`: `after_event`, `before_event`, `unspecified`

## 4. Composition rules

A record is a sequence of blocks:

1. **Noise blocks** — background sentences with no criterion content
   (demographics, vaccine details, mild symptoms, clinic logistics).
2. **Criterion blocks** — one criterion statement with chosen attribute
   values. The statement text is built so that the criterion phrase and
   each attribute cue are separate, recordable spans, e.g. subject cue
   ("her mother"), negation cue ("was not"), timing cue ("in 2015").
3. **Distractor blocks** — criterion words that assert nothing:
   discharge instructions ("return to hospital if..."), questions,
   quoted general information, negated checklists. These produce **no**
   inference. They teach the model that a word is not a fact.

Variation axes, all seeded: template choice, names and pronouns, ages,
dates, day counts, word order where the template allows it, casing,
punctuation, spacing noise, common typos, abbreviations, and Unicode
punctuation. Variation never edits inside a recorded span after the
fact; any transform that would move bytes runs during composition, so
the cursor stays exact.

Balance rules: every criterion x polarity x subject x timing cell that
the templates can express gets examples; at least a third of records
contain a distractor; at least a fifth contain two or more inferences;
some records contain no inference at all. The floors are enforced by
the checker at counts of 1000 and above, where they are statistically
meaningful. One cell family is unreachable by design: congenital
anomaly templates name the baby, who is the patient, so its
other-person cells never occur.

## 5. Self-checks (generator must prove its own gold)

Nothing is emitted unless it validates first. `--check` validates the
generated records in memory, and `--check-file PATH` re-reads emitted
JSONL from disk. Both fail closed unless:

- every span slices the UTF-8 bytes at a character boundary and the
  slice equals the substring the recipe recorded;
- criterion spans do not overlap each other;
- every non-default attribute has at least one cue span;
- re-running with the same seed reproduces byte-identical output;
- cell counts meet the balance floors above.

## 6. Training shape this feeds (next slice, not this one)

The current encoder (D = 128, 3 layers, W = 320, about 670k
parameters, one CPU thread) has headroom on an M2 Pro with 96 GB:

- one window for the whole shown narrative (W = 2048 covers the
  2,000-byte cut), D = 384-512, 8-12 layers: roughly 10-40M
  parameters, still a tagger, still CPU-trainable in hours;
- heads: BIO criterion spans (as today) plus per-span attribute heads
  whose evidence is trained against the synthetic cue spans, so an
  attribute prediction can cite its cue bytes and be refused when it
  cannot;
- abstention trained explicitly on distractor and ambiguous records.

Mixed training (synthetic gold + real flag-labeled spans) and the
evaluation protocol are specified when the generator lands and its
output has been eyeballed. Real held-out reports stay the final exam;
synthetic held-out cells measure the attribute behaviour real data is
too sparse to measure.

## 7. Non-goals

- No free-text generation anywhere. The model tags and classifies
  spans; it never writes prose.
- No claim that synthetic performance transfers until it is measured
  on real held-out reports.
- No change to the rulebook, the verifier gate, or arm A0.
