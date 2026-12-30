# Rendered Button release checks

These tests run Chromium against the real MosaicBook server, generated React and
Web Component preview code, and existing toolkit Button stories. Each backend
has the same Button assertions covering accessibility, action dispatch,
disabled behavior, and small, medium, and large sizes. The React fault case
injects a missing transpiler through the browser request adapter and expects a
visible error message.

The browser runtime script requests use package-lock-pinned local copies. The
tests still exercise the browser's rendering, hit testing, shadow DOM, and
JavaScript execution. Failed cases retain screenshots and a browser trace.

From this directory, run:

```sh
npm ci --ignore-scripts
npx playwright install --only-shell chromium
MOSAICBOOK_COMPILER=/absolute/path/to/mosaic-compile npm test
```

Set `MOSAICBOOK_URL` to use an already running server. CI runs this suite
alongside catalogue compilation in the MosaicBook stories workflow.
