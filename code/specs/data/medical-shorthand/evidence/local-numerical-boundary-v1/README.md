# Local numerical dependency boundary

After v2 training completed, the user requested keeping numerical tooling local.
The [boundary specification](../../../../ADJ-LOCAL-NUMERICAL-TOOLS.md) and
[local qualification commands](../../LOCAL_QUALIFICATION.md) describe the change.

Standard medical CI now installs no numerical Python packages. Its actual
stdlib/native fixture command passed 64 tests in 18.807 seconds using
`/usr/bin/python3 -S`. The captured environment check confirms NumPy, JAX,
JAXlib, Optax and Chex are unavailable in that process. Dependency inventory
matches the seven already-approved names; no allowlist changed. The document
shard check also passes. Exact commands and source identities are recorded
beside the logs.

This subset does not qualify neural extraction, gradient training, optimizer
resume or the full native-reader consultation. All four previous numerical
commands remain explicit local qualification without silent skips or automatic
installation. The completed [v2 numerical evidence](../layout-repair-v2/README.md)
is unchanged. Its admission-failure statements describe the earlier proposal;
this later change withdraws that CI acquisition rather than approving packages.
