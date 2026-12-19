---
category: Python
---

# A model paraphrase inherits the provenance of the text its prompt quoted

ADJ105's phase-1 training set had a "paraphrase" tier: a permissive local model
(Qwen3-8B, Apache-2.0) rewrote synthetic notes, so its output looked like
open-weights-model text, which the repo owner's rule allows. But the prompt
handed the model each fact's existing wording (`Existing wording: "{quote}"`),
and that wording came from Claude-written templates, which the rule forbids.
Many paraphrase quotes copied the template phrasing verbatim ("He denies any
recent trauma", "History of GERD"). When the templates were replaced by mined
sentences, the paraphrase tier would have carried the retired wording straight
back into training; it was caught only by tracing where each tier's prompt text
came from.

The fix excluded the tier at assembly (`assemble.EXCLUDED_TIERS`, with the
reason recorded in the dataset manifest) until it is regenerated from the
mined template tier, and the phase 1b tests scan the generated text for the
retired phrasings, stored as a fixture marked not-training-data.

Do differently: provenance flows through prompts. When a model's output becomes
training text, record and check the provenance of every string placed in its
prompt (examples, "existing wording", few-shot demonstrations), not only the
model's licence. Retiring a source means retiring everything derived from it.
