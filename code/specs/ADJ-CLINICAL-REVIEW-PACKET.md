# Licensed real-text annotation and clinical review packet

## Purpose and current scope

Prepare actual public case-report prose for the user's clinical reviewers after
the negative synthetic-reader pilot. Reuse the existing ADJ106 licensed real
corpus. Do not generate, paraphrase or prelabel clinical prose. Do not run a model
on the new annotation packet before independent reviews are returned.

This first packet is annotation calibration and future training material, not
a confirmatory held-out benchmark. The source corpus was available to earlier
ADJ readers, including the transferred encoder. Preserve that exposure. Use only
the original `train` partition; preserve and exclude original validation/test
and any benchmark/exclusion IDs before inspecting their text. Published case
reports are formal prose and do not establish performance on clinical shorthand.

## Source selection and byte provenance

Pin the existing compressed source dataset and its provenance metadata by hash.
Admit only records whose retained per-article licence supplies a CC BY licence
URL and no NC/ND restriction, whose canonical text hash is correct, and whose
source identifier and split agree with the original deterministic ADJ106 split.
Select twelve eligible articles by a declared stable hash order, not by model
success. Keep a ledger of exclusions and selection failures.

The initial release approves this twelve-article cohort through an installed
per-article index: canonical hashes, original provenance, exact section/paragraph
maps and fixed order. Validate/compare/export must check that index as well as
the three source-file locks. A self-consistent packet inventory cannot establish
source approval. The index has the same trust as installed application code;
authenticated publication remains a separate requirement.

Identify a case/patient/clinical-presentation section through explicit heading
patterns. Select up to three consecutive non-heading paragraphs, each at most
2,500 UTF-8 bytes. Preserve the selected bytes exactly, including whitespace;
do not truncate long paragraphs or rewrite narrative. If no suitable section
exists, report an exclusion and continue in the frozen order. Retain complete
canonical article snapshots, their original attribution/licence metadata,
original XML hashes and links, section boundaries and local/absolute byte maps.
Existing canonicalization is disclosed as a transformation of XML; annotation
offsets refer to the saved canonical UTF-8 bytes, not the original XML bytes.

Retain supplied creator and copyright attribution, corroborated by public PMC
OAI JATS metadata. Preserve its retrieval URL/response hash and distinguish its
envelope from the original Europe PMC XML hash. Article DOI and inherited CC BY
version must agree. Keep canonical article bytes unchanged. Source acquisition
is a separate curation step; installed review tooling operates offline.

## Annotation contract

Use an open clinical annotation layer, not the tiny reader's eight-value schema.
A frame records fact/uncertainty/query, experiencer, predicate, concept text,
polarity, certainty, time, optional original quantity/unit strings, and one or
more exact evidence quotes with occurrence indices. Quotes resolve to UTF-8 byte
spans on CPU. Permit overlapping and discontinuous evidence: reject unsupported
frames at a later reader-training adapter rather than biasing the clinical gold
to the current model's limitations. Neither a guessed normal form nor a source
quote establishes clinical truth; annotate what the text reports.

Each reviewer explicitly records not-started/partial/complete/excluded coverage.
An empty template never means a reviewed negative. A complete empty annotation
requires an explicit no-assertion rationale. Partial and excluded records stay
out of scored/exported complete-label data. Unannotated spans remain unknown.
The packet supplies no model predictions, existing table-derived labels or
suggested clinical answers to the reviewers.

## Review workflow and training boundary

Supply two independent blank review files and a reviewer guide. Reviewers select
quotes and clinical meanings; tools compute exact offsets. Compare reviews as
sets of complete semantic frames and evidence spans, ignoring record ordering
and free-form reviewer notes. Preserve disagreements. A separate adjudication
must resolve disagreements with a rationale and references to both review-file
hashes. Never silently choose a reviewer or treat model output as adjudication.

Also supply blank CSV entry forms plus an identity/attestation file. They contain
unit IDs and empty cells, not source prose or predicted labels. Import treats
cells literally, retains original forms, validates quotes and produces the same
JSON review contract. Multiple evidence rows can share a frame ID only when
their clinical attributes agree. Do not publish returned private reviews or
reviewer identities without consent.

Reviewer IDs are pseudonymous. Clinical qualifications, independence and rights
to use their annotation are human attestations, not something software proves.
Require explicit completed human-review attestations for both reviewers and,
when necessary, an adjudicator before export. Record provenance and label status
as human-attested rather than independently credential-verified. Export retains
the calibration/training-only role; it cannot create a fresh held-out claim.
No training is performed by packet preparation or validation, and the existing
human-reviewed synthetic export gate remains unchanged.

## Acceptance evidence

1. Create a twelve-article packet with byte-preserved real prose, attribution,
   source hashes, article-level exposure and two blank reviewer assignments.
2. Validate deterministic selection, split/exclusion/licence/hash failures,
   multibyte and repeated quotes, discontinuous/overlapping evidence, partial
   labels, disagreement/adjudication and incomplete-review export rejection.
3. Verify every selected unit against its complete canonical article snapshot.
4. Publish selection counts and an annotation handoff; report zero reviewed
   labels until actual reviewer files are supplied. Run no clinical accuracy or
   frontier comparison on unreviewed labels.
