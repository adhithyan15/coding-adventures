---
category: CI & GitHub Actions
---

# A skipped job can emit a check name across event namespaces

A first attempt to repair a missing required check split one dynamically named
roll-up into PR-named and push-named jobs, each protected by a disjoint event
condition. A design review caught that a job excluded by its condition still
appears as a skipped job in the workflow run. Because `workflow_dispatch` can
run against an arbitrary branch, a dispatch on a PR head could emit the
PR-named skipped check before that PR's real roll-up completed. The event
conditions separated execution, not check identity.

Do not treat mutually exclusive job conditions as isolated check namespaces.
When a required context must be event-specific, use one event-dependent gate
or isolate the events at the workflow level so the other named job is not
instantiated. Confirm exact check names and conclusions on hosted runs for PR,
push, and dispatch events before claiming the identity is correct. A static
name on an ineligible job is still part of the check-name design and can be
accepted as a skipped required check by GitHub.
