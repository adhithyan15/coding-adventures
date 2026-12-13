---
category: Supply chain & CI pinning
---

# Before adding an npm dependency, check the allowlist and prefer an approved package that already provides the capability

**What went wrong.** The PF02a responsive gate added `puppeteer-core` to drive Chrome and
grew `npm-allowlist.json` to admit it. The "Repo-wide metadata contracts" job failed with
"The approved dependency set may only shrink: puppeteer-core" (spec B06): a new dependency
name needs the owner's explicit review, and an allowlist edit in the same PR is not one.

**Fix.** `@playwright/test` was already approved (and pinned at 1.64.0 elsewhere), and its
`chromium.launch({ executablePath, chromiumSandbox })` does everything the gate needed. The
driver was rewritten on it, `puppeteer-core` dropped, the allowlist restored to main's.
Playwright adds `--no-sandbox` by default, so `chromiumSandbox: true` must be set to keep
Chrome's sandbox on.

**Next time.** Before adding any npm dependency, read the allowlist and ask whether an
approved package already provides the capability. Run
`python3 code/scripts/third_party_dependency_policy.py check --ecosystem npm --base-ref origin/main`
before pushing.
