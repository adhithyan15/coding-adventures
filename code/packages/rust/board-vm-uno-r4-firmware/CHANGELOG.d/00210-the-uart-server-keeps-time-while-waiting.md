- Fixed: `uno-r4-wifi-uart-server` read nothing while it waited for its host,
  so a silence longer than 89.5 s left `time.now_ms` behind by that much, with
  no error. Its receive wait now reads the clock on every poll (#24261). The
  stream probes named in the issue never wait on a line.
