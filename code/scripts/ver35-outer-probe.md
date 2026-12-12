# Fixed outer observer fixtures

`ver35_outer_probe.py` runs six fixed trusted Linux fixtures under a separate
root strace observer. It accepts no candidate path or program. The fixtures
check uid/gid 65534, no supplementary groups, zero effective/permitted/
inheritable/ambient capabilities, no-new-privileges, empty environment, denied
root trace-file access and harmless signal0 refusal against the root supervisor.
The descriptor fixture detects leaked saved shell/export descriptors; only the
three standard streams and ls's own enumeration descriptor may be visible.
Observation includes successful exec and normal terminal exit.

The root observer has only SYS_PTRACE/SETUID/SETGID within the private Docker
container; its authority is absent from the subject. The rootfs is read-only,
network is none, IPC private, and pids/memory/CPU/private trace scratch are
bounded. There are no host mounts, devices, credentials or registry pulls.
Configured proxy defaults are explicitly unset; the subject environment is
cleared before exec. Host tools/configuration must be trusted and immutable.
The fixed trusted tools' ldd closure is not permission to inspect candidates
by executing their loader. Tool bytes and trace/output identities are recorded.

The root supervisor exports canonical bounded framing on a channel separate
from subject output. Candidate-like stdout/stderr is data, not authoritative
trace. Fixture recognition is deliberately narrow, not a generic trace parser
or capability verifier. Docker's default seccomp profile and the host tool
versions are not independently admitted publication policy by this selftest.
Future candidate staging still requires data-only ELF admission, the reviewed
strict observer reader, complete evidence/policy/source/artifact binding and
every required control. F13 stays unavailable; exit0 here authorizes no release.

The runner bounds host commands and always attempts exact scoped container and
owned image-tag cleanup, checking identity and container absence. Unknown
cleanup refuses the result. An import client timeout may leave uncertain daemon
work; this is a failure, never proof of quiescence. No shared arbitrary image id
is force-removed. The probe uses the local managed Docker socket and fixed
client locations; an embedding trusted application may supply its own admitted
absolute Docker executable. It never pulls an image.

From the repository root:

```sh
python3 code/scripts/ver35_outer_probe.py
VER35_LIVE_DOCKER=1 python3 -m unittest discover -s code/scripts/tests -p test_ver35_outer_probe.py
```

Without the explicit live profile, ordinary unit tests skip that fixture and
establish no live observer qualification. The CLI always attempts the real
profile and exits nonzero on unavailable, malformed or failed observations.
