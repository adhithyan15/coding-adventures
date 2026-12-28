# Local decomposition and the limits of vocabulary gates

MYCIN's architecture separates a local prose reader from CPU execution over
versioned rulebooks. Patient data need not leave the selected computer. Local
execution alone does not establish HIPAA compliance, operational privacy, or
clinical safety.

The historical `bench/` ladder reported that normalization changes allowed
qwen2.5:1.5b (986 MB) to match the four development vignettes; larger models did
not consistently do better. `train/` reported a Gemma-3-1B LoRA improvement from
0/4 to 4/4 on those same small controls. These are engineering observations,
not independent clinical validation or a reliability estimate.

A closed vocabulary rejects unknown labels. It cannot detect an incorrect but
valid label, wrong negation, wrong patient/time scope, or omitted evidence.
Consequently the former claim that every model size necessarily fails safely
was incorrect. Exact source bytes make an interpretation inspectable; they do
not prove that the model understood those bytes correctly. Likewise, choosing
structured findings before generating prose does not guarantee that generated
prose preserves the intended meaning. Synthetic labels require audits and an
independent real-text assessment before clinical claims.

The current bounded consultation is documented in
[mycin_session](../medical-shorthand/mycin_session/README.md). It preserves raw
reader outputs, explicit CPU terminology normalization, scope/uncertainty,
contradictions, grouped follow-up questions, immutable corrections and native
replay. Its LR scores remain uncalibrated, its clinical rules unconfirmed, and
its dose model illustrative. No broad medical-safety or clinical-equivalence
claim follows from successful replay.
