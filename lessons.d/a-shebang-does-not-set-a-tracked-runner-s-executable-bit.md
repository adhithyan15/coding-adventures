---
category: BUILD files & dependency management
---

# A shebang does not set a tracked runner's executable bit

A script can have a valid shebang and still fail repository lint or direct
execution when Git tracks it without an executable mode. Check both the first
line and the tracked mode for tool scripts; add the executable bit when the
script is intended to run as a command. Running it through `python3` locally
does not validate the tracked file mode.
