---
category: Supply chain & CI pinning
---

# An npm audit retry loop that calls every failure an outage hides a new advisory in a pinned test dependency

**What went wrong.** Venture's web interaction gate pins `jsdom` 25.0.1, a
test-only dev dependency. When GHSA-wp8c-jm64-5g84 (high) was published for
the `parse5` 7.x that `jsdom` 25 pulls in, `npm audit --audit-level=high` in
`scripts/build-all.sh` and `build-all.ps1` started failing on every PR that
rebuilt Venture, on Linux and Windows. The scripts retry any non-zero exit four
times with the message "npm advisory service unavailable or audit failed", so
the job log read like an outage. Only the audit report printed between the
retries showed it was a real finding. No code in the PR had changed.

**The fix.** Upgrade `jsdom` to 31.3.0, which depends on `parse5` ^8.1.1 and is
past the advisory's range (#22437). Run both web backends' interaction tests
and `npm audit` on the emitted projects
(`scripts/build-all.sh --emit-only`, then `npm install`, `npm test` and
`npx npm@11.19.1 audit --audit-level=high` in `target/mosaic-venture-browser/
html` and `webcomponent`).

**What to do differently.** When an `npm audit` step fails after its retries,
read the report printed before the first retry before calling it an outage.
The longer-term fix is to drop `jsdom` for an injected DOM interface and a DOM
the repo owns (UI92), so the gate has no third-party parser to audit.
