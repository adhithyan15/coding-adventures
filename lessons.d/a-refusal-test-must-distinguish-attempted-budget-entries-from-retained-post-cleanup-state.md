---
category: Testing & coverage
---

# A refusal test must distinguish attempted budget entries from retained post-cleanup state

A bounded analysis can count an attempted entry, refuse the batch, and clear its precision maps before returning. Do not use the retained map length as the attempted-count oracle: after a refusal, the map may correctly be empty even when the source fixture independently proves the limit plus one was attempted.

Derive the attempted count from the fixture construction or retained ledger counter. Assert the post-cleanup map size separately, and keep checks for the refusal diagnostic and absence of proof writes. This verifies both the source-derived boundary and atomic cleanup without expecting transient state to survive.
