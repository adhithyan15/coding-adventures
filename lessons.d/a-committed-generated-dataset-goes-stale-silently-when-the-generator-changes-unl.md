---
category: Python
---

# A committed generated dataset goes stale silently when the generator changes unless a test regenerates a prefix and compares

ADJ106's template tier was generated once, then a template with a grammar slip ("The a maculopapular
rash") was fixed in `templates.py` without regenerating `data/template.jsonl.gz`. Every byte check
and the verifier passed on the stale file, because the stale file was internally consistent. It was
caught only by regenerating into a scratch directory and comparing. Fix: `test_synth.py` now
regenerates the first 200 records from the seed and requires equality with the committed file.
Do differently: any committed artifact produced by a seeded generator gets a freshness test
(regenerate a prefix, compare), and a verifier that checks self-consistency is not a freshness check.
