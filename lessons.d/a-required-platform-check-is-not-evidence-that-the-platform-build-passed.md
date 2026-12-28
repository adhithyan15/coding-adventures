---
category: Repo policy / workflow reminders
---

# A required platform check is not evidence that the platform build passed

A portability spec described hosted Windows execution as verified even though
the repaired Windows recipes had not run successfully. A requirement for a
future hosted check is not a completed result. State the exact-head hosted
build as the verification requirement and say execution is pending until that
build passes. Keep local metadata or recipe-path checks separate from platform
execution evidence.
