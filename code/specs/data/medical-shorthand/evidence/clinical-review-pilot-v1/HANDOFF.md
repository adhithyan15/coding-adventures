# First clinical annotation handoff

Ready for independent review: **twelve public case reports, 31 paragraphs**.
There are **zero reviewed labels**, model predictions or training exports.
Original source credit, copyright notices and licences are in [SOURCES.md](SOURCES.md).

These are previously exposed ADJ106 **training** articles. All 35 original
validation/test reports were excluded. The selected cases are annotation
calibration and possible future training material; they are not a new blind
benchmark or evidence of medical accuracy. Formal case prose does not establish
performance on clinical shorthand. No clinical accuracy or frontier comparison
has been run on this packet.

## What to give reviewers

Arrange two independent clinicians and a distinct adjudicator if disagreements
need resolution. Give each reviewer:

1. [REVIEWER_GUIDE.md](REVIEWER_GUIDE.md).
2. [review_units.txt](review_units.txt), plus `articles/` for complete context.
3. [SOURCES.md](SOURCES.md) and [sources.json](sources.json).
4. Their own `reviewer_a/` or `reviewer_b/` assignment folder.

Each folder has `coverage.csv`, a blank `frames.csv`, and `identity.json` for a
pseudonymous ID and explicit human attestations. Structured JSON assignments
are also provided. Reviewers select exact quotes; software computes byte offsets.
They need not count bytes manually. Keep completed assignments independent until
both are submitted. The owner confirms qualifications privately and retains
returned files locally; publication of identities/notes needs consent.

`ARTIFACTS.json` inventories the initial distribution. Reviewers edit copies of
their assignment forms; the canonical article snapshots remain unchanged.

Empty/partial assignments never become negative training examples. Clinical
concepts are unrestricted by the tiny model's vocabulary. Overlapping and
discontinuous evidence and literal quantities/units are allowed. The guide
defines coverage, normalization, reported assertions and uncertain context.

## Owner's validation workflow

From `code/specs/data/medical-shorthand` in the repository, set `PACKET` to this
directory. Use fresh private output directories:

```sh
python -m clinical_review.cli validate "$PACKET"
python -m clinical_review.cli import-worksheet "$PACKET" /private/returned-a/coverage.csv /private/returned-a/frames.csv /private/returned-a/identity.json /private/imported-a
python -m clinical_review.cli import-worksheet "$PACKET" /private/returned-b/coverage.csv /private/returned-b/frames.csv /private/returned-b/identity.json /private/imported-b
python -m clinical_review.cli compare "$PACKET" /private/imported-a/review.json /private/imported-b/review.json
```

Comparison preserves disagreements and incomplete coverage. Consensus requires
two distinct completed human attestations. A third adjudicator resolves remaining
disagreements with a rationale bound to both original review hashes. Then:

```sh
python -m clinical_review.cli export "$PACKET" /private/imported-a/review.json /private/imported-b/review.json /private/reviewed-export --adjudication /private/adjudication.json
```

Omit `--adjudication` when no adjudication is needed. Exports preserve
`calibration_training_only`, full source attribution, raw reviews and byte maps.
Some completed units can export while other units stay pending; the report keeps
that distinction. Software records human attestations, not credential verification
or clinical truth. No training begins automatically, and the current tiny reader
needs a deliberate adapter for this richer annotation schema.

## What was verified

The corpus lock and independent installed article index authenticate source
digests, attribution, fixed cohort order and paragraph maps. All 31 units match
their complete canonical article snapshots. Original XML identities and separate
PMC OAI response identities are retained. Copyright/creator attribution and the
inherited CC BY version were corroborated for every source.

The original 107-report corpus contains 72 train and 35 validation/test reports.
The fixed-order selection considered 25 train candidates: twelve selected,
twelve without the required explicit unrestricted CC BY URL, and one without an
eligible bounded case section. Selection stopped at the declared cohort size;
these exclusions are not whole-corpus prevalence estimates.

Twenty-seven new tests pass. Tests plus actual preparation/validation/comparison
cover 92% of this application. Mandatory independent security review passed after
adding the independent source trust root and complete attribution. The
[pending review report](pending-review-report.json) confirms no exportable units.

A fresh, independently adjudicated and source-disjoint evaluation cohort remains
necessary for the proposed paper. Clinical rulebook validation is a separate
task from annotation of these reported facts.
