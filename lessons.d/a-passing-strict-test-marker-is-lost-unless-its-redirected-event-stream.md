---
category: CI & GitHub Actions
---

# A passing strict test marker is lost unless its redirected event stream is retained

The strict native snapshot fixture logged its completion marker into a Go test
JSON stream redirected to a runner-temporary file. The independent assertion
script required the exact subtest to pass, but printed only selected passing
facts marked `F2:` or `PROBE:`. Its successful job log therefore omitted both
the strict marker and the original event stream; downloading that log could
not recover them after the runner exited.

Retain the existing JSON file explicitly, including on failure, with an
OS/run/attempt artifact identity and bounded retention. Missing evidence must
fail retention. Keep the existing execution and assertion gates intact, and
upload the exact event file rather than its temporary parent or raw payloads.
The marker records fixture checks against in-memory expected facts; it does
not make complete configuration or argv preimages externally reconstructible.
