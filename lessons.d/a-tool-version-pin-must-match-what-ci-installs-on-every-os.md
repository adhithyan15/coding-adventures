---
category: Supply chain & CI pinning
---

# A tool version pin must match what CI installs, on every OS and at the path the tool is found by

The Kiln npm pack pinned npm 10.9.9, "the one Node bundles". CI installs
`npm@11.13.0` over it, so every pilot test failed on Linux while passing on a
developer machine. Windows passed for another reason: there
`npm install --global npm@X` goes to a separate prefix, so `npm --version` says
X while the copy beside `node.exe` stays bundled.

Before pinning a tool, grep the workflows for how CI installs it, and test with
the same install. When a tool is found from another tool's directory, check the
version of that copy on each OS, not the one `PATH` runs.
