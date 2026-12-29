# Changelog

## Unreleased

- Ported the E2E tests off `pytest` onto the zero-dependency
  `coding_adventures_test_bootstrap` TAP v14 harness; all 27 tests are preserved.
  The module-scoped `server` fixture became a lazily started shared server stopped
  by `shutdown()`; tests are collected with the shared `register_namespace`. `BUILD` and
  `BUILD_windows` no longer borrow the conduit package's virtualenv: they build the
  conduit extension and run the tests with `PYTHONPATH` pointing at the conduit
  and test-bootstrap `src/` directories.

- Windows: added a `BUILD_windows`. The POSIX `BUILD` ran `bash BUILD` in the
  conduit package, which searched for `libconduit_native.*` (cargo names the
  Windows cdylib `conduit_native.dll`) and used `.venv/bin/python`, so the build
  failed with "no libconduit_native found" once the native crate was rebuilt.
  The new script builds the extension, copies the `.dll` to the `.pyd` name and
  runs the tests with `.venv\Scripts\python.exe`.

### Phase 1 — Full Flask-like demo (WEB03)

- **8 routes** exercising every WEB03 DSL feature: `GET /`, `GET /hello/<name>`,
  `POST /echo`, `GET /redirect`, `GET /halt`, `GET /down`, `GET /error`, and any
  unmatched path handled by a custom not_found block.
- **`@app.before_request` filter** — blocks `GET /down` with `503 Under maintenance`
  before any route lookup (fires for every request, including unmatched paths).
- **`@app.after_request` filter** — logs every request method and path to stdout.
- **`ctx.json` helper** — `GET /hello/<name>` returns `{ message:, app: }` JSON.
- **`ctx.html` helper** — `GET /` returns an HTML greeting page.
- **`ctx.halt` helper** — `GET /halt` returns `403 Forbidden` unconditionally.
- **`ctx.redirect` helper** — `GET /redirect` returns `301` to `/`.
- **`@app.not_found` handler** — custom `404` HTML page with the unmatched path.
- **`@app.error_handler`** — `GET /error` raises intentionally; handler returns
  `500` JSON with error detail.
- **`app.settings["app_name"]`** — app name printed at startup and in responses.
- **38 E2E tests** covering all 8 routes plus settings, before-filter for
  unmatched paths, redirect location header, and JSON echo parsing.
