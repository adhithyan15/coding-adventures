---
category: Repo policy / workflow reminders
---

# Resolve the canonical specification path before appending a new section

Guessing a SAFEX21 filename created a second specification instead of
appending to the canonical pattern-vm spec. The duplicate was caught before
publication, its complete text moved to the existing spec, and the unpublished
specification commit corrected before implementation. Resolve the path with
`rg --files code/specs` first, inspect the selected file, and check the staged
name/status list for an unexpected new file sharing a spec number.
