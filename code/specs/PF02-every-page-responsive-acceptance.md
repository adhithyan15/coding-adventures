# PF02 — Every-page responsive acceptance

## Requirement

Mobile is a first-class consumer of **every page**, regardless of whether it
contains diagrams. Responsive design is required for landing pages, product and
package pages, documentation, blog indexes and articles, factory/about pages,
generated reports, demos, and future web surfaces. A page is not accepted on
desktop evidence alone. This requirement applies to navigation, headings, prose,
cards, tables, code, forms, screenshots, diagrams and footers alike.

This is the acceptance contract for incremental implementation, tracked in
[#21037](https://github.com/adhithyan15/coding-adventures/issues/21037). It does
not claim that the current sites already satisfy the checks below.

## Route-complete evidence

Derive the route inventory from the actual built/deploy artifact, not a hand-picked
list of attractive examples. Every emitted HTML page must have a result bound to
its bytes and inherited CSS, fonts, shell, build settings, browser and check
versions. Include redirects and explicitly state their expected destination
behavior. A missing route, failed navigation, failed asset or unexecuted check
is incomplete evidence, never a pass. Reconcile inventory count and identities
against the deployment manifest so newly generated pages cannot escape coverage.

Run browser containment and readability checks for every route at 320, 360,
390, 768 and 1280 CSS pixels, starting at the narrowest width. Cover portrait and
landscape, light and dark themes, browser text zoom at 200%, and reflow equivalent
to 400% zoom at a 1280-pixel desktop viewport. Check primary content/navigation
with JavaScript disabled on static pages; interactive pages must additionally
exercise their actual controls and states with JavaScript enabled. Their static
fallback and any essential runtime requirement must be explicit.

Expensive performance sampling may use representative routes; label that scope
accurately and retain the existing performance/accessibility thresholds. It is
separate from the route-complete responsive gate. A shared template passing does
not establish that every page's distinct content fits it.

## Acceptance criteria

- No page-level horizontal overflow, clipped or overlapping content, distorted
  images, hidden essential navigation, or controls outside the usable viewport.
  Do not hide page overflow to silence a measurement. Check meaningful element
  bounds and scroll ancestors, not only `document.scrollWidth`.
- Text remains readable at its final rendered scale, and user zoom is not
  disabled. Long titles, URLs, identifiers and non-Latin/RTL content have usable
  wrapping. Test the actual fonts and loaded styles; source character counts or
  CSS regex assertions alone are insufficient evidence.
- Navigation, sidebars, forms, menus and disclosure controls work with keyboard
  and touch, retain visible focus, and do not trap scrolling or obscure focused
  content. Verify control sizes/spacing and labels in actual rendered states.
- Tables, code and irreducibly dense diagrams may scroll **within** an explicitly
  contained and accessible region. Give keyboard access and visible guidance
  when scrolling is required. Preserve readable labels/content and offer a
  suitable equivalent explanation for complex visual relationships. Local
  scrolling is not a blanket substitute for a usable narrow layout.
- Media uses appropriate intrinsic sizing, aspect ratio and responsive bounds.
  Content remains intelligible in light/dark themes, high contrast and print.
  Essential information cannot depend only on color, hover or animation.

## Diagnostics and negative controls

Record per-route content identity, viewport/theme/interaction state, browser
version, measured failures and targeted screenshots. Bound audit time, route
count, resource requests and diagnostic output; load only the intended local
artifact and report any unexpected resource request. Host access belongs behind
narrow, injected audit adapters with explicitly scoped capabilities.

Prove that the gate detects an omitted route, a wide uncontained child, clipped
content hidden by an ancestor, missing CSS, an unusable narrow navigation state
and unreadable scaled text. Keep these negative controls independent from the
page producer. Manual review of representative screenshots complements geometry
and interaction assertions; it does not replace every-page coverage.

## Current evidence boundary

At `origin/main` revision `b8c46151789851bd285ee041d4d45468fbb22742`,
`code/sites/blog/release-web-quality.ts` runs Lighthouse with desktop form factor
and 1350-by-940 screen emulation (`mobile: false`). Its products suite selects
routes. Products verification checks output integrity, scripts and links across
the site; selected docs tests pin CSS containment rules. These checks have value,
but none establishes every-page mobile acceptance.

Implement the inventory, findings, shared layout fixes and required checks
incrementally. Keep unresolved page defects and missing evidence visible in
GitHub Issues; do not describe the site as qualified until its actual coverage
supports that claim. The current SVG viewport fix is one component improvement,
not evidence that other pages or the future Mermaid integration passed.

## Related contracts

[PF00](PF00-portfolio-refresh.md) owns the portfolio structure and web-quality
goals. [MD03](MD03-static-responsive-diagrams.md) adds requirements for static
diagram semantics, typography, SVG safety and the diagram engine bridge; it does
not narrow this every-page requirement. Broader Forme/Markdown assurance remains
tracked in [#21012](https://github.com/adhithyan15/coding-adventures/issues/21012).
