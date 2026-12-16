---
category: Testing & coverage
---

# A byte-range check proves a label points at its own quote, not that it carries the right fact

In the ADJ105 fact-first synthetic generator, each prose fragment was numbered
(`[[k|...]]`) when its fact was rendered, and then the fragments were shuffled
into reading order. The label step looked fragments up by their *list position*
instead of the number baked into them. Every byte range was exact, every
`bytes[start:end] == quote` check passed, and about 90% of the labels named the
wrong predicate ("No HTN" labelled `ecg(new_st_elevation)`). It was caught only
by eyeballing printed examples.

The verifier answers "does this span say what the label claims it quotes?", not
"is the claim the right one for those words?". For generated data the second
question needs a second, independent route to the answer. The fix keys the map by
the number stored in each fragment and rejects a record when the span's words do
not match the fragment the key names. `test_synth.py` adds the independent route:
every labelled quote must match a template registered for exactly that
(predicate, polarity).

Do differently: whenever labels are produced by construction, add a test that
re-derives the label from the finished text by a different path, and read a dozen
rendered examples before generating thousands.
