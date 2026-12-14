---
category: CI & GitHub Actions
---

# Keep temporary signed download URLs out of captured tool error summaries

A read-only GitHub Actions job-log request returned a 403 whose stderr included
a temporary signed blob URL with a query credential. I copied the complete stderr
into a private observation summary before noticing that the URL was sensitive.
I removed that summary and retained a sanitized replacement with the status and
redacted error description. The signed URL was not replayed or retained.

When a tool error contains a signed URL, token, or other temporary credential,
keep it out of terminal output, receipts, and messages. Preserve the useful
status, endpoint shape, and run/job identity with the query removed. If later
log retrieval is needed, wait until the run is complete and use the supported
log-download path; do not replay the temporary URL or change authentication
configuration based on the error alone.
