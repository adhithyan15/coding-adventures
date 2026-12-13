---
category: Cross-platform & Windows BUILD_windows
---

# A verified Windows process image needs a separate query status

In a bounded Windows Job refusal diagnostic, a member was confirmed by handle
membership and reported as running, but its image showed `unavailable`. That
single word could mean the Win32 image API failed, returned an invalid length,
found an empty basename, raised an inspection exception, or successfully
returned a literal basename with that value. The log could not distinguish
those cases, and did not establish which one occurred.

Keep the sanitized basename and a separate closed query status. Capture the
saved Win32 error immediately only when the image API reports failure; do not
read stale last-error state on success. Keep the diagnostic bounded and
refusal-only: no full paths, arbitrary exception text, added rights, retries,
or acceptance changes.
