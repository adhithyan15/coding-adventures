# Licensed real-text clinical review

This standard-library application prepares public ADJ106 case reports for
independent clinical annotation. It imports no model and performs no training.
The [specification](../../../ADJ-CLINICAL-REVIEW-PACKET.md) defines its boundaries.

The first cohort has twelve original **train** articles and 31 case paragraphs.
Earlier ADJ readers could access these sources: they are calibration and potential
training material, not a fresh test set. Formal published prose does not establish
performance on clinical shorthand. Original validation/test and benchmark source
IDs remain excluded.

The [ready-to-review handoff](../evidence/clinical-review-pilot-v1/HANDOFF.md)
contains the actual source paragraphs, attribution and blank assignments.

## Prepare and validate

Run from `code/specs/data/medical-shorthand`, with Python 3.12 or later:

```sh
python -m clinical_review.cli prepare ../adj106-pv-causality/training/data/real_naranjo.jsonl.gz ../adj106-pv-causality/training/data/real_naranjo_stats.json ../adj106-pv-causality/training/phrasebank/exclusions.json /private/new-packet
python -m clinical_review.cli validate /private/new-packet
```

`sources.lock.json` pins input files. `approved_sources.json` is an installed
trust root containing article digests, provenance, creator/copyright attribution
and paragraph maps. Validation checks this independent index, not merely hashes
supplied by a packet. Expanding the cohort requires a reviewed index update. It
is trusted like installed code; it is not a publisher signature or protection
against replacing the installation itself. Tests explicitly inject fixture authority.

Snapshots retain ADJ106's NFC normalization, whitespace/table handling and email
redaction. Paragraphs are unchanged slices of those snapshots; offsets do **not**
index original XML. Public PMC OAI JATS metadata corroborates authors, copyright
notices and inherited licence versions, with retrieval URLs/response hashes.
The OAI envelope has its own hash, separate from the old Europe PMC XML identity.
No model labels or old table-derived annotations are supplied to reviewers.

## Clinical handoff

Give each reviewer the [guide](REVIEWER_GUIDE.md), `review_units.txt`, `sources.json`,
the complete `articles/` context and one independent assignment. They can use its
blank `coverage.csv`, `frames.csv`, `identity.json`, or the structured JSON review.
Keep assignments independent until both return. Quotes resolve to exact UTF-8
offsets on CPU; no manual byte counting is required.

```sh
python -m clinical_review.cli import-worksheet /private/new-packet /private/returned-a/coverage.csv /private/returned-a/frames.csv /private/returned-a/identity.json /private/imported-a
python -m clinical_review.cli compare /private/new-packet /private/imported-a/review.json /private/imported-b/review.json
python -m clinical_review.cli export /private/new-packet /private/imported-a/review.json /private/imported-b/review.json /private/reviewed-export
```

Disagreements require a distinct adjudicator, rationale and both original review
hashes. Supply the resulting JSON through `--adjudication`. Empty/partial
assignments never mean reviewed negatives. Two distinct IDs and explicit human
attestations are required; software cannot verify qualifications or independence.
Labels say `human_attested_consensus` / `human_attested_adjudicated`.

Exports retain raw reviews and `calibration_training_only` exposure. Completed
units can export while others remain pending, with that coverage reported. There
is no adapter to the current tiny reader: open concepts, quantities, overlapping
and multi-span evidence need deliberate schema/training support. Gold is not
narrowed to improve that model's score. The synthetic reviewed-export gate is unchanged.

Returned reviews/private notes remain local. Publishing reviewers' identities or
notes requires consent; pseudonymous IDs suffice. Article licences stay attached.
The annotation-rights attestation grants CC BY 4.0 to new annotations only.

## Validation and host boundary

```sh
python -m unittest clinical_review.test_review -q
```

Tests cover source authority, exclusions, byte evidence, rich frames, coverage,
consensus/adjudication, spreadsheet conversion and immutable exports. The adapter
uses bounded reads/decompression and exclusive private outputs. Pure modules
receive values/bytes. The [capability manifest](required_capabilities.json) records
authority and remaining generated-binding/confinement gaps.
