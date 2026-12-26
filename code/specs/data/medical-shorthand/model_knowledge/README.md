# Executable rulebooks authored from model knowledge

This application starts with twelve clinical proposals written by the Codex
assistant from pretrained knowledge. Doctors review concrete executable assets;
they do not have to author every rule from scratch. The original model output is
[draft.jsonl](draft.jsonl), with [authoring limits](AUTHOR.json). It is not an
extractor-training corpus or a clinically approved knowledge base.

The first scope is adult antibiotic safety review: six interaction cards and six
patient-specific precaution cards. Outputs request review. They do not diagnose,
prescribe, declare safety or compute a dose. A medication-safety question yields
`hypothetical_review_flag`, preserving the distinction between asking about a
drug and taking it. Adult context, patient experiencer and assertion/time
qualifiers are explicit. Historical allergy information remains eligible.

## Run the actual CPU demonstration

From `code/specs/data/medical-shorthand`, with built, selected ADJ binaries:

```sh
python -m model_knowledge.app build /private/knowledge-review --cli /bin/adj-lang-cli --verify /bin/adj-verify
python -m model_knowledge.app live /private/knowledge-review /private/live-question /models/Phi-4-mini-instruct-Q4_K_M.gguf --cli /bin/adj-lang-cli --verify /bin/adj-verify
```

Build installs two namespaced assets in shared CAS, executes 249 declared
structural cases, preserves input/ADJ/proofs and generates `REVIEW.md`, twelve
cards and independent blank reviewer CSVs. The positive/negative test expectations
were authored with the model draft; they are engineering controls, not independent
medical gold. Cases cover each missing premise, family/denied/uncertain/questioned
inputs, time changes and joint family-member substitutions.

The explicitly seeded mutation omits historical-allergy support. Its regression
must fail. A case revision restores the original saved rules using the identical
interpretation with no model call. Old/new cases replay exactly. A fresh
socket-denied replay imports no neural runtime. This is a correction experiment,
not a claim of automatically identifying every affected historical decision.

The live command uses the existing pinned 3.8B Phi teacher on a test-only shorthand
question. Its prompt supplies a small normalization glossary. Raw output, source,
schema, reference and strict score are retained without hand editing. It is a
task-specific integration demonstration, not zero-shot generalization, a tiny
reader accuracy improvement or evidence of frontier medical performance.

## Defensible provenance

The compiler's optional `source_trust` marks saved model-draft citations
**inferred**. The quote's exact bytes identify what the author proposed; they do
not prove its medical validity or reveal the author's training documents. Model
weights/build identifiers are not available for replaying this assistant's draft
generation. Decision replay uses the saved draft instead.

All assets and cases remain candidates requiring clinical review. Corroborating
label passages may be added to the review packet separately, with their source
status and byte identities. They do not automatically convert model proposals
into validated guidelines. Doctors should check indication, exceptions, severity,
input definitions and current local guidance. Returned comments stay private;
the tool does not silently apply a checked box or publish identities/notes.

The original pointer examples pin an earlier compiler. Because adding source
trust changes that implementation hash, use the previous published epoch
`d83288412655edc824528003c3cae18d69f25fb2` to replay pre-extension asset records.
Existing source/spec bytes without `source_trust` lower identically; provenance
pins are intentionally not relaxed. Parent demo and reader weights are unchanged.

## Verification and limits

```sh
python -m unittest model_knowledge.test_knowledge -q
```

Native integration requires actual ADJ binaries and fails if they are missing.
Pure card/compiler controls run in lightweight CI. The application reuses the
existing resource-limited native supervisor, source/binary bindings and private
exclusive writes. Its [capability profile](required_capabilities.json) records
host requirements and remaining binding/confinement gaps.

This is a bounded atomic rulebook interface. Quantities/unit arithmetic, complete
medication reconciliation, severity ranking, authenticated clinical publication
and validated treatment decisions remain beyond the demonstration. A stronger
author can run during asset development while the deployed reader and CPU engine
remain local; no patient data is needed for drafting these public-knowledge cards.
