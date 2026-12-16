---
category: Python
---

# A per-record count of supplied overrides makes every record change when one override is added, which destroys the predicted blast radius

**What went wrong.** The ADJ106 pipeline record carried `overrides.supplied = len(overrides)`. A correction-locality run applied one signed override to a 430-document pool and 413 records changed their `record_sha256`, because every record, matched or not, now said "1 supplied". The predicted blast radius (1 record) looked wrong by a factor of 400.

**Fix.** A record lists only the overrides that *matched its own input* (`applied`, `ignored`). Whether an override applies is a function of the input bytes (sha256 equality or substring) and nothing else, so the changed set equals the predicted set exactly.

**Rule.** Anything stored in a per-case record must depend only on that case. Pool-level facts (how many overrides were configured) belong in the experiment log, not in the record whose hash is used to prove locality.
