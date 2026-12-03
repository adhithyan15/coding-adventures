---
category: Security boundaries
---

# Native TeX isolation must preserve the distribution paper-size data

The first isolated ordinary-book control reached xdvipdfmx but failed with
`Unrecognized paper format: a4`. Mounting the TeX distribution and its generated
configuration was insufficient: this image's libpaper also reads the installed
`/etc/paperspecs` database. A trace of a harmless unrestricted control identified
that dependency. Mount only the installed public paper database/configuration
read-only, rather than exposing all of `/etc` or treating the failed build as
proof that a malicious read was blocked. Keep an ordinary PDF positive control
beside every native refusal test.
