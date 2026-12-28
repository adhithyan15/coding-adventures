---
category: CI & GitHub Actions
---

# Workflow Python installs must expose their packages to the central dependency inventory

The MYCIN numerical job passed, but repository metadata CI rejected its
`pip install -r` command: automation dependencies must be declared inline so
`python_pins.py` and the trusted monotone tool inventory can see each name.
A pinned requirements file is useful for reproducing the research environment;
it does not satisfy that separate workflow inventory contract.

Keep the active numerical requirements untouched during a qualified training
run. Expose the actual required package names in CI, then check both central
pins and the tool inventory. A newly visible dependency still needs owner
review if it is outside the trusted approved set. Do not hide the installer,
widen an allowlist quietly, remove tests, or claim the metadata gate passed.
