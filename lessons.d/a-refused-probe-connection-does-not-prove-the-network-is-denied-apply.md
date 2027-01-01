---
category: Security boundaries
---

# A refused probe connection does not prove the network is denied: apply your own sandbox

The first `nonet.sh` probed `127.0.0.1:9` and a documentation address, and if
both failed with `EPERM` it concluded that some sandbox already denied the
network and ran the command as it was. An outer profile that allows one
loopback port (an agent's allow-list proxy) fails both probes and still lets
the command connect. A probe shows only that the addresses tried are refused.

Fix: always apply our own `sandbox-exec` profile, and refuse if it cannot be
applied. On macOS 26.7 a sandboxed process can apply a second profile only if
it is identical to the one in force, so this also refuses inside any other
sandbox. Probe the addresses the proxy variables name as well, and add the
one-port outer profile as a negative control, with a plain run of the same
command under it showing that it does connect.
