# Independent clinical extraction review

Annotate what the public case-report text reports, with evidence. This is not a
new-patient diagnosis, guideline endorsement, causal-truth adjudication or model
assessment. No suggested answers or predictions are supplied.

## Assignment and source context

Read `review_units.txt` in order. Stable unit IDs identify 31 paragraphs from
twelve articles. Consult full canonical articles in `articles/` as needed;
`sources.json` supplies attribution, links and licences. Record contextual
ambiguity. These sources were previously available to ADJ readers and will not
be presented as a blind confirmatory test.

Work independently until both reviews return. Use a pseudonymous reviewer ID;
the owner confirms qualifications/independence privately. Do not add registration
numbers, contact information or private patient information. Keep originals unchanged.

## Entry forms

Use your assigned `reviewer_a/` or `reviewer_b/` folder. Open CSV columns as text;
formulas are unsupported. Preserve headers, IDs and UTF-8. The owner converts
returned CSVs to checked JSON; approve that interpretation if conversion is
ambiguous. Structured JSON is also available.

In `coverage.csv`, set each paragraph to:

- `not_started`: not reviewed, the initial state.
- `partial`: some assertions labelled; other text remains unknown.
- `complete`: all clinically meaningful assertions/questions in this unit were
  considered. With no frames, give an explicit `empty_reason`.
- `excluded`: unsuitable/outside the agreed task. Give `empty_reason`, with no frames.

Complete coverage means more than verifying the listed frames. Missing labels
matter. The tiny reader's vocabulary does not limit annotations. Use notes for
interpretation difficulties, relevance or indispensable context outside the unit.

In `frames.csv`, add one row per frame/evidence quote:

| Column | Meaning |
|---|---|
| `unit_id` | Assigned paragraph ID |
| `frame_id` | Your local ID: letters/digits/underscores/hyphens |
| `kind` | `fact`, `uncertainty`, `query` |
| `subject` | Consistent experiencer; distinguish patient, family, other people and unknown |
| `predicate` | Consistent clinical category, e.g. condition, symptom, medication, allergy, measurement |
| `value` | Your normalized clinical concept, unrestricted by the tiny model's vocabulary |
| `polarity` | `affirmed`, `denied`, `unknown` |
| `certainty` | `certain`, `possible`, `unknown` |
| `time` | `current`, `historical`, `planned`, `unknown` |
| `quantity`, `unit` | Optional exact original strings; retain case and do not convert values |
| `quote` | Verbatim evidence copied from this paragraph |
| `occurrence` | Zero-based occurrence of that exact quote within this paragraph |

Facts have certain reported assertion status and affirmed/denied polarity.
Uncertainties are possible/unknown. Queries have unknown polarity and certainty;
they do not assert an answer. “Certain” describes the text's assertion, not your
confidence that a medical claim is scientifically true.

Use the described case timeline, not today's date. Include temporal evidence and
choose `unknown` if the reference time is ambiguous. This version does not encode
a full event graph or numerical clinical computation.

Select enough evidence for experiencer, negation, uncertainty and time, not just
a noun. For discontinuous evidence, repeat a frame ID and identical attributes
on additional rows with different quotes. Overlapping frames are allowed. If
indispensable evidence is only outside the paragraph, mark partial/excluded and
explain. Software checks exact bytes, not whether a quote entails the meaning.

An authors' diagnosis, causal statement or Naranjo score is a reported claim.
Do not convert missing information into a negative finding or add facts solely
from outside knowledge. Use consistent normalization. Differences stay visible
for adjudication.

## Attestation and adjudication

In `identity.json`, enter your pseudonymous `reviewer_id`. Set attestations true
only when met. `annotation_rights_granted` means you grant CC BY 4.0 redistribution
and reuse of **your new annotations**. It does not relicense articles or authorize
publishing private notes/identity without consent. The owner privately confirms
clinical qualification; software records an attestation, not verification.

Two completed, independent reviews can establish attested consensus. A third
independent reviewer resolves disagreements after the independent pass, choosing
a complete annotation/exclusion with a rationale. That adjudication references
both original review hashes; editing either invalidates it. The owner retains
reviews, disagreements and adjudication locally and operates the tooling.

For the owner: an adjudication document has the following structure. Get packet
and review hashes from `compare`. Copy each chosen unit from an original review
(quotes/occurrences), not the normalized comparison display containing derived
byte fields. An adjudicator may correct that unit with their own reviewed
frames. Supply only completed disagreements and a substantive rationale; the
template below is deliberately incomplete and cannot authorize export:

```json
{
  "format": 1,
  "packet_sha256": "FROM_COMPARE",
  "review_sha256": ["FIRST_REVIEW_HASH", "SECOND_REVIEW_HASH"],
  "reviewer_id": "adjudicator_01",
  "attestation": {
    "human_reviewed": false,
    "clinical_qualification_confirmed_by_owner": false,
    "independent_review": false,
    "annotation_rights_granted": false
  },
  "resolutions": [
    {
      "rationale": "",
      "unit": {
        "unit_id": "ASSIGNED_UNIT",
        "coverage": "complete",
        "empty_reason": "",
        "notes": "",
        "frames": []
      }
    }
  ]
}
```
