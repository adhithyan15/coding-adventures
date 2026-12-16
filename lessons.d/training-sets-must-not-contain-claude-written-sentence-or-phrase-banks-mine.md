---
category: Repo policy / workflow reminders
---

# Training sets must not contain Claude-written sentence or phrase banks; mine them from licensed real text or a licensed open-weights model

The ADJ106 template tier shipped with 70 Naranjo phrasings, 173 drug-event pairs and three renderer outputs
that a Claude worker wrote by hand, and a plan to have Claude render narratives for training (that attempt was
blocked by Anthropic's terms classifier, stop reason `reasoning_extraction`). The repo owner's rule (2026-12-16):
every natural-language sentence or phrase in a training set comes from licensed real text, an open-weights model
whose licence permits training on its outputs, or the owner. The fix was a miner (`phrasebank/mine.py`) that
derives slot-patterns with per-pattern provenance from PHEE and CC BY case reports, a generator that only selects,
slot-fills, orders and perturbs, and a test that every byte of every training-tier text is attributed to a mined
unit or to listed glue (space, newline, full stop). Next time: before writing any list of phrases, names or
sentences into a data generator, ask where the text comes from; code and prompts are fine, phrase banks are not.
Thin real banks are reported, not padded.
