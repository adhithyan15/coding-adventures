# Required capability qualification

F13 in `release_gate.py` implements the owner's
[VER35d baseline](../specs/VER35d-required-capability-floor.md) for every supported
publication lane. Behavior claim tiers and capability qualification are separate.
No independent VER35 verifier/handoff is wired yet, so F13 reports `not-run`
and blocks eligibility. This is an unavailable qualifier, not a certifier.

An otherwise complete candidate receives `decision: incomplete`, including a
dry run. Existing failing floors still produce `refused`. Neither result is
`publishable` or `dry-run-pass`. A zero-capability declaration, an effect
certificate label, builder success flags, a name change or owner authorization
cannot bypass F13. There is no capability pass/opt-out CLI flag or accepted
candidate-authored qualification record.

`--report-only` retains its diagnostic zero exit status, while the stored gate
decision remains blocked. Report/notes/ASSURANCE generation stays usable.
Consumers must check the actual gate decision; claim tiers and diagnostic
process status confer no approval. The workflow's attestation step explicitly
requires `publishable` plus the matching artifact digest, and publish jobs
depend on that successful step.

Future #21161 work must integrate independent exact source/export/declaration/
closure/interface/static/runtime/evidence/artifact/policy qualification before
F13 can pass. #21183 isolates untrusted packaging from that authority. Owner
hardware artifact approval remains separate under #21163. No registry account,
credential or publishing workflow is changed by this increment.

Run from the repository root:

```sh
python3 -m unittest discover -s code/scripts/tests -p test_ver35_release_floor.py
python3 -m unittest discover -s code/scripts/tests -p test_release_gate.py
```

The tests construct an otherwise valid old-floor fixture, supply untrusted
success claims, and verify the default capability block. The original gate
regression uses a trusted verifier stub only inside its isolated unit test;
public-mode tests use the real unavailable qualifier. A test also executes only
the inspected workflow refusal step with harmless data and no token environment.
