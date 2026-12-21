---
category: CI & GitHub Actions
---

# Pinned interpreter text does not establish that its bootstrap step executes

The Keras CI guard found the setup-python action and Python3.12.16 text
somewhere in its shared job. A reviewer inserted only `if: false` in the
named setup step: both the actual portfolio route and the independent
model-job preflight still ran seven passing tests on the local interpreter.
That did not establish that hosted CI would install the declared runtime.

Pin the unique named setup block, exact trusted action and nested version
profile, absence of suppression/conditional headers, and ordering before the
preflight. Reject missing, duplicated, reordered and overriding setups as
well as hidden/flow-profile forms outside the admitted structure. Keep other
model steps extensible. Preserve actual two-route baseline and semantic
failure controls, rather than treating a helper assertion as execution proof.
This bounded activation check is not a proof of arbitrary YAML or hosted
workflow execution; actual protected CI remains a separate evidence lane.

A later review supplied a second setup-python action with a quoted `uses` key
or quoted action value. YAML decoded both normally, but a plain-text action
counter missed them. Admit a bounded known action/step profile instead: reject
unrecognized encodings before counting actions. Keep independent plain model
runs supported and validate the negative fixtures with a separate semantic
YAML oracle; that oracle is qualification tooling, not a hidden CI dependency.

A closed action profile must still admit the documented shapes of other model
steps sharing the job. The normalization helper's explicit compiler environment
first failed the Keras grammar composition test. Admit only that exact named
helper, plain single key/current-job path and command; test extra keys, wrong
paths and encoded mappings as semantic failures. Grammar compatibility does
not execute the other helper or establish its model assurances.

When the shared pin advances, mutate the exact named setup block. Replacing the
first Python version in the whole workflow can hit an unrelated earlier job;
the real model setup then remains incompatible and a negative test passes for
the wrong reason. Retain that observation without calling it RED, bind the
owned fixture to the unique model-bootstrap body, and require its intended
stale-version refusal before changing the checker. Keep the current composed
profile as an explicit positive beside the stale negative.
