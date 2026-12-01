### VOS-D213 Windows Job cleanup fallback

- Avoid a redundant direct-root termination after the current Job termination call succeeds, while retaining the existing root wait, Job accounting, sticky uncertainty, and cleanup deadlines.
- Keep the direct-root fallback when Job termination fails and the root remains pending.
