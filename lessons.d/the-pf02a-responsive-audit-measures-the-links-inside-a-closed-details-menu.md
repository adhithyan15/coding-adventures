---
category: Testing & coverage
---

# The PF02a responsive audit measures the links inside a closed details menu, so a closed panel must be display none

**What went wrong.** PR #21420 added a CSS-only `<details class="nav-menu">` disclosure to the landing page header. Its panel is `position: absolute` and is only visible when the disclosure is open. The open menu looked right in screenshots and local unit tests passed, but the Deploy Root Landing Page job failed PF02a with 52 "blocking uncontained" findings at every width below 1180 px. Each finding was a link inside the *closed* panel (`details.nav-menu > nav.site-nav.nav-pop > a`) reported as extending past the right edge of the viewport. The PF02a audit walks every element's bounding box, and Chrome still gives a closed disclosure's absolutely positioned content a layout box.

**Fix.** Give the closed panel no layout box: `.nav-menu:not([open]) .nav-pop { display: none; }` (and `.nav-panel` on the products site). The open state is unchanged. Tests in `landing.test.ts` and `products.test.ts` now assert the rule is present.

**Do differently.**
- Run the real gate locally before pushing any header or nav change: `cd code/sites/blog && npm run bootstrap && CHROME_PATH=/opt/pw-browsers/chromium npx tsx responsive-audit.ts --out /tmp/r.json =../landing-page/dist`.
- Hand-taken screenshots of the open state are not evidence for the closed state.
- The landing build reads committed sources, so commit (a WIP commit is fine) before rebuilding `dist`. Otherwise the audit tests the old CSS.
