# Finite validator startup resources

inspect_startup_envelope(trace_bytes, argv=trusted_argv, runtime=staged_identities)
checks every startup record before the independently verified pure filter.
The pure function performs no host operation. Input trace origin and actual
staged runtime identities remain trusted caller premises.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_startup.py

The fixed x86_64 profile tracks one fd3 lifetime, exact read-only runtime and
self proc/cgroup targets, bounded read buffers and fd-audit directory entries.
Unknown targets refuse even for failed operations. File mappings may execute
only from the open fixed runtime DSO; anonymous mappings cannot execute. Memory,
entropy, flags and self-only setup operations have finite bounds. Unknown forms
refuse rather than becoming permissions. Runtime catalog entries cannot select
new paths or widen the policy; selected identities are bound canonically.

The profile is separately authored for the validator/runtime, not generated
from a candidate trace or exported as grants to the package. A real installed
diagnostic accounts for its94 startup records using about4.4 MiB of observed
mappings and40 bytes of requested entropy, then verifies the observed pure
program and27 output writes plus exit. This is finite resource accounting,
not proof of loader/resolver correctness or that library code was never entered
before the filter. Kernel, container, protected observer, memory/vDSO effects,
source/tool/support authenticity, full static/generated interfaces and owner
approval remain explicit requirements. Eligibility and capability verdict stay
not-evaluated; F13 stays unavailable. See VER35u and #21222.

The installed capture composition now emits schema
ver35-installed-outer-diagnostic-v2. Its runtime_policy report binds startup
accounting and observed filter/post-install agreement to the same trace,
launch and selected staged runtime identities. Version1 diagnostics retain
their original structural-only scope. No registry/account/key operation occurs.
