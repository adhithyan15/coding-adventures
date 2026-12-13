---
category: Cross-platform & Windows BUILD_windows
---

# A successful Job termination makes direct root termination an unnecessary fallback

On Windows, the overflow-control cleanup successfully terminated its Job and
later observed the root signalled and the Job empty, but then also called the
direct-root termination fallback while the root still appeared pending. That
extra operation produced a WinError 5 and made the supervisor retain an
uncertain cleanup result. Keep the existing root poll and bounded wait, but
only use direct-root termination when the current Job-termination attempt
failed and the root remains pending. A successful Job termination is not proof
of quiescence; the existing root wait and Job-zero accounting are still
required. Do not infer a cause for the separate live-member Cargo refusal from
this overflow-control result.
