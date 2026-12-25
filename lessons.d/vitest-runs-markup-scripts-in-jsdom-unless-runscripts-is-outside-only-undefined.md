---
category: Repo policy / workflow reminders
---

# vitest runs markup scripts in jsdom unless runScripts is outside-only; undefined does not turn it off

### What went wrong

Every `environment: "jsdom"` test in the repository ran `on*` handlers and
created `<script>` elements found in markup, because nobody had set
`runScripts` and it was assumed to be off, as it is for a bare `new JSDOM()`.
jsdom says this mode is not a sandbox.

In vitest 4.1.12, `dist/chunks/index.DC7d2Pf8.js` line 434 (`setupVM`) and line
502 (`setup`) destructure the user's `environmentOptions.jsdom` with the default
`runScripts = "dangerously"`. A destructuring default applies when the value is
`undefined`, so omitting the key and writing `runScripts: undefined` both give
`"dangerously"`. jsdom accepts only `undefined`, `"outside-only"` and
`"dangerously"` (`jsdom/lib/api.js` line 226), so `"outside-only"` is the value
to set.

### What to do

- In a vitest config:
  `environmentOptions: { jsdom: { runScripts: "outside-only" } }`.
- In a file with a `// @vitest-environment jsdom` pragma, the config value still
  applies. Without a config, add
  `// @vitest-environment-options {"runScripts": "outside-only"}`.
- `--environment jsdom` on the command line has no flag for this option, so the
  project needs a config file that sets it.
- A bare `new JSDOM(html)` already leaves markup inert. happy-dom 21 defaults
  to `enableJavaScriptEvaluation: false`.
- A negative control must use a route that really runs. `<script>` assigned
  through `innerHTML` never runs, in any mode, so it proves nothing. Dispatch
  `error` at an `<img onerror>`, click a `<button onclick>`, or append a created
  script element.
- Exception: the Mosaic web-component emitter wires its controls with inline
  `onclick` attributes, so tests that drive its output still need
  `"dangerously"` (venture-browser's web acceptance test, VisiCalc's
  `webcomponent-typography.test.mjs`, task-app's `webcomponent-host.test.ts`).
  A test like that can import output that is generated only in a release
  workflow, so a plain `npm test` does not show the breakage: run the build
  script first. Tracked in #23013. `"outside-only"` there fails as "the
  click did nothing", not as an error.
