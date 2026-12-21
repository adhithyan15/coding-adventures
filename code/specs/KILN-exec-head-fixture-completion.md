# Exec-head fixture completion

The poller-versus-settle integration test must test one line per exec and
same-thread ordering without making a terminal executable race its own exit.
The hosted failure at f411cc7 retained exactly 25 a and 25 b records but one
short-lived b was conservatively refused as mismatch. The log does not identify
which final image observation caused that refusal. Production observation and
all refusal rules remain unchanged.

## Invocation-owned protocol

Each a prepares an invocation-owned FIFO descriptor and execs b in place.
The descriptor survives that exec. The b probe reports its own executable
identity and blocks reading a completion token. A harness observer reads the
actual sidecar as complete lines become available. Only a confirmed b record,
independently matched against the live process executable identity, authorizes
writing the token to that invocation's FIFO. The probe checks the token,
reports completion and exits zero. No fixed lifetime sleep substitutes for
completion; existing run deadlines bound a broken protocol. All descriptors,
observer goroutines and children belong to this harness invocation.

## Oracles and controls

A deterministic subprocess regression must first fail against the existing
probe because the completion protocol is absent. It then establishes identity,
liveness before release, successful completion after the correct token, and
failure on EOF or a wrong token. The integration test retains its existing
status acceptance and additionally requires one a and one b per thread group,
a before b, matching thread identities, independent executable identities and
one completion report per child. Missing, duplicate or reordered records and
incorrect identities must be rejected by standalone negative controls.

The production supervisor, sandbox, policy, classifier, status vocabulary,
timeouts and selectors are outside this change. Kernel integration results are
incomplete when the environment cannot provide namespaces; they are never
reported as passing through a skip. Existing hosted red evidence is retained.
