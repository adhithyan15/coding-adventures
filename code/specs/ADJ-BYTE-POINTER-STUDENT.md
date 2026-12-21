# Byte-pointer student and MYCIN bridge

## Purpose

Extend the medical-shorthand demonstration with an actually trainable compact
extractor. Its output vocabulary is a supplied schema, rather than a set of
hard-coded pharmacovigilance classes. The first schema is medical; schema
portability is not a claim of zero-shot generalization to arbitrary domains.

## Model contract

The model consumes original UTF-8 bytes. A small bidirectional byte encoder
predicts BIO evidence boundaries and factorized semantic attributes: kind,
subject, predicate, value, polarity, certainty and time. Evidence quotes are
always sliced from the original input. UTF-8-aware constrained decoding forbids
partial-character boundaries. No generated quotation or character-offset
conversion is accepted. Invalid semantic combinations are withheld, not repaired
into a different assertion. Meaningful uncovered bytes remain explicit gaps.

Use an explicit schema, architecture, training seed and data identity. Schema
vocabularies come from training data only. Inputs exceeding the configured
context fail explicitly in this first student; no silent truncation. This first
student handles non-overlapping evidence frames. Overlapping training frames
are rejected rather than silently dropped; nested-frame support is future work.

Inference is local CPU by default. Training and inference have no endpoint or
download fallback. Serialization uses numeric NPZ arrays with pickle disabled,
plus a checked JSON manifest. Replay uses the saved interpretation and existing
ADJ engine without importing the neural runtime. Byte-valid citations establish
where the model looked, not whether its interpretation is clinically true.

Validate architecture budgets and numeric archive headers before allocating
checkpoint tensors. Existing compact ADJ106 encoder weights may initialize a
larger student with new factorized heads. A later local update may carry forward
weights and schema columns into a label union, with fresh optimizer state
explicitly distinguished from an exact interrupted-run resume. Periodic
weight-only checkpoints are immutable and separate from final evaluation output.

## Data contract

Preserve the existing reviewed-export path. A separately identified exploratory
silver tier may use a pinned permissively licensed local teacher to render
structured specifications. The assistant supplies code and structured concepts,
not narrative training examples. Record raw completions, model/prompt identities,
acceptance checks and rejected records. Automatic checks do not constitute human
review; exploratory training must explicitly opt into silver data.

Assign semantic source families to splits before composition or augmentation.
Only combine source records from the same split. Retain origin IDs and group
identities in every augmented record, deduplicate finished texts, and refuse
cross-split origin/family/text collisions. Report distinct source families as
well as augmented record counts; combinatorial volume is not independent data.

Repair rejected clauses through the pinned local teacher while retaining every
raw completion, parent record and code identity. Repairs remain silver and keep
their original split family. Preserve case by default; changing case requires an
explicit source declaration because units and medical symbols are case-sensitive.

Provide bounded-memory sharded generation, deterministic seeds and resumable
source collection. Whitespace, byte-safe character noise and composition can
augment licensed/model-generated text without introducing authored prose.
Evaluation reports strict joint semantic/span scores, byte validity, coverage,
and errors by attribute. Synthetic held-out results are infrastructure evidence,
not a substitute for independently adjudicated real clinical text.

## MYCIN / reusable rulebook boundary

The runtime is domain-neutral: medical specialties are installed asset packages,
not branches in its evaluator. LLM-authored candidate rulebooks are first-class
assets. A bounded typed-rule intermediate representation supplies relation
signatures, safe variables, rule bodies and exact source warrants. Deterministic
lowering produces ADJ; a model cannot inject executable host commands or arbitrary
ADJ strings. Package applicability and validation status are explicit. Candidate
packages require an explicit research override for execution; they do not
silently become reviewed clinical knowledge.

An asset can declare per-argument input domains. Compile these to package-local
CPU-filtered views and ground the filters in a separate immutable JSON interface
snapshot. The rules' original source warrants remain intact. Reserve generated
input-view predicate names and an unambiguous package delimiter. Bound view
expansion, compiled bytes and combined case size. Exercise single and joint
qualifier perturbations: a shared subject variable can conceal a scope defect
when only one finding is perturbed.

This first asset language is positive Datalog over atoms, with explicit finding
polarity/time/certainty. It does not yet model medical quantities, unit arithmetic,
default negation, guideline precedence or arbitrary ADJ computations. Unsupported
programs fail rather than pretending these features were checked. A future second
small model can propose typed computation plans; direct fact/query lowering is
deterministic and already supplies correct training pairs for that narrower task.
Do not imply that a second neural model was trained in this implementation.

Case records reference immutable package versions and retain the original reader
interpretation. A case-scoped interpretation correction can be replayed immediately;
an immutable correction record can later supply a regression example. Retraining
can affect other cases and therefore requires full evaluation. Do not claim that
successful-proof leaves capture negative dependencies or establish complete
cross-case invalidation; that experiment remains separately specified.

Reuse the existing antibiotic contraindication and dose-cap assets unchanged.
Only supported current, certain, affirmed patient findings can become active
contexts/risks. Family, historical, denied, uncertain and questioned findings
cannot activate those constraints. Missing or conflicting inputs remain explicit
review requirements. Return constraint findings, never a claim of prescribing
safety or an independently validated treatment recommendation.

Store installed rulebooks as immutable content-addressed packages and reference
their digests from case records. Verify objects on read. A digest proves package
identity, not medical validity or authorship. Preserve the distinction between
native execution, literal quotation verification, and clinical source validation.
Do not claim full clinical provenance when the inherited rulebooks contain
unquoted definitions or unvalidated assumptions. Native decision replay compares
recorded output bytes and pins the executable, adapter and rulebook identities.

Candidate programs run under observed hard memory/CPU limits, bounded captured
output and a wall timeout in a fresh supervisor process. Fail closed when the
host cannot demonstrate enforcement. These resource checks do not establish OS
filesystem confinement or clinical validation. The first enforcement evidence
is Linux; Mac behavior requires its own measured validation.

## Acceptance evidence

1. Train a compact student from real numeric gradient updates; publish its
   architecture, parameter count, weights/data hashes and unedited evaluation.
2. Demonstrate UTF-8 / repeated-text boundaries, invalid semantic combinations,
   incomplete inputs, unknown vocabulary and malformed weight/schema rejection.
3. Exercise split isolation and deterministic augmentation with negative controls.
4. Run the trained student through ADJ and replay without loading its weights.
5. Exercise the MYCIN bridge's negation/time/experiencer/uncertainty exclusions,
   shared rulebook reuse, tamper detection and byte-identical native replay.
6. Publish failures and limitations. No frontier accuracy, clinical validity or
   general-purpose extraction claim follows from a small synthetic pilot.
