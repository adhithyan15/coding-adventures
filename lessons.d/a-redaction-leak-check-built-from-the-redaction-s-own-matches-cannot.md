---
category: Cryptography & security review
---

# A redaction leak check built from the redaction's own matches cannot find what the redaction missed

The first `publish_copy.py` for Board VM bench runs (BVM20) found
identifiers with regexes (`mac=<12 hex>`, `usbmodem<serial>`) and then
"verified" the copy by searching it for the exact strings those regexes had
captured. A security review ran it on real run data. The ESP32 MAC still
appeared 33 times in `bench.log`, in esptool's colon form
(`MAC: xx:xx:…`), and the debug bridge's serial appeared 66 times in
OpenOCD's `Serial# = …` form. Both passed the check, because the check
could only ever confirm the redaction's own matches.

The fix layers independent defences:

1. **Allowlist what is published.** Tool logs stay private, and an
   unexpected file under `raw/` stops the copy instead of being dropped.
2. **Harvest values from every file**, in every spelling the tools print,
   and replace each value case-insensitively and with any separators.
3. **Check by shape, not by value.** Scan for anything that looks like an
   identifier: a separated MAC, an identifier field not followed by
   `REDACTED`, a device or home path, or the host name. Scan file names too.

Each layer has a negative-control test: disabling it must fail a test.

What to do differently:

* A redaction check must not reuse the redaction's own patterns or matches.
* Test the redactor on the real tools' line shapes, not only on the
  project's own fields.
* Run the redactor on real data and grep the result for the real values
  before calling a copy publishable.
