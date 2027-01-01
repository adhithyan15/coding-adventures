## [Unreleased] — Scan sparse checkpoint membership

- Scan a bounded candidate batch across retained sparse checkpoint roots without reading page bodies. Publish membership only after the read-only walk completes.
