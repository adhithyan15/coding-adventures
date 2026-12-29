- The artifact CLI process tests no longer first-run a new executable under
  their 5 s limit. macOS assesses new executables one at a time, so other
  builds on the machine made every run time out. Stubs are shared files run
  once when installed and linked into each sandbox; the CLI is run once too.
