### Security

- **Bounded-memory subprocess output capture** (#13179, filed alongside
  #13178 during #12027's drop-panel security review). Both `compile()`
  (`compiler.go`, pre-existing) and `analyzeDegradations()`
  (`degradations.go`) used `cmd.CombinedOutput()`, which reads a
  subprocess's *entire* stdout+stderr into memory before `maxCompilerOutputBytes`
  (1 MiB) ever gets checked — the cap only truncated what got *returned*,
  not what the server had already allocated to hold it. Combined with
  #13178 (a page could otherwise trigger repeated `/api/degradations/`
  requests), a misbehaving or pathological subprocess invocation had no
  actual memory bound.

  New `cappedWriter` (`compiler.go`) is an `io.Writer` that keeps at most
  `limit` bytes and silently discards anything beyond that *as it
  arrives*, wired in as `cmd.Stdout`/`cmd.Stderr` in place of
  `CombinedOutput()`. `Write` always reports success for the full input
  (never short, never an error) so the subprocess's pipe never sees a
  short write and gets killed mid-stream merely for exceeding a
  diagnostic-message size limit — this bounds what the server *holds
  onto*, not how much the subprocess produces or how long it runs (a
  wall-clock/CPU bound is a separate, unfiled concern, not part of this
  fix). Both call sites' truncation-marker behavior on the final message
  is unchanged.

  Verified: `cappedWriter`'s own unit tests (single write under/at/past the
  limit, 1000 small writes — the actual shape a subprocess's pipe-copying
  produces, not one big write — staying capped, and the truncation marker
  only appearing when input actually exceeded the limit), plus real
  end-to-end runs against the actual `mosaic-compile` binary confirming
  both `/api/degradations/` and `/preview/` still succeed identically.

- **Origin/Host validation on every route** (#13178, filed during #12027's
  drop-panel security review). Binding to `localhost` alone doesn't stop a
  page open in the developer's own browser from reaching this port — nor
  does it stop DNS rebinding, where an attacker-controlled domain resolves
  to `127.0.0.1` after the browser's same-origin checks already passed for
  that domain. Either way the `Host` header the server actually receives
  still names the untrusted domain, not `localhost`. `GET
  /api/degradations` made this a materially bigger deal than it already
  was: each request spawns a real `mosaic-compile` subprocess, turning a
  drive-by cross-origin `GET` into repeated build invocations.

  New `requireLocalOrigin` middleware (`security.go`) wraps the entire mux
  once, in `main.go`, rather than per-route — a route added later is
  protected automatically. Rejects any request whose `Host` doesn't name
  `localhost`/`127.0.0.1`/`::1` (with or without a port); and — when an
  `Origin` header is present, as it always is for a genuine cross-origin
  `fetch()` — additionally rejects one whose `Origin` doesn't either (this
  is what catches a same-machine page fetching this server's real
  `localhost:PORT` URL directly, which the `Host` check alone wouldn't
  catch, since `Host` is just where the request was addressed, not where it
  came from). A request with no `Origin` header at all — ordinary
  same-origin page loads, `curl` — passes on the `Host` check alone.

  **Security-review round 2 caught a real bypass in round 1's Origin-only
  design**, before this ever shipped: `GET /preview/{backend}/...` is
  specifically designed to be loaded via `<iframe src=...>` (that's how
  this tool's own browser shell displays a compiled component), and a
  cross-origin *navigation* — which is exactly what an iframe load is —
  carries no `Origin` header at all per the Fetch spec. A hostile page
  embedding `<iframe src="http://localhost:PORT/preview/...">` would have
  sailed straight past an Origin-only check: `Host` reads correctly as
  `localhost` (that really is the destination), `Origin` is simply absent,
  and the request reaches a handler that spawns a real subprocess per
  request — the exact DoS this fix exists to prevent, for the exact
  endpoint shaped to be embedded this way. Fixed by additionally checking
  `Sec-Fetch-Site`, sent by every modern browser for every request type
  including navigations (unlike `Origin`) and not spoofable by page JS:
  `Sec-Fetch-Site: cross-site` is rejected outright, independent of whether
  `Origin` is present.

  Existing handler-level tests are unaffected: they call `srv.mux.ServeHTTP`
  directly, bypassing this wrapper, which sits outside the mux specifically
  so it doesn't have to be threaded through every existing test's request
  construction.

  Verified against the real running server: a forged `Host` header → 403; a
  correct `Host` with a forged `Origin` → 403; a correct `Host` with no
  `Origin` → 200; a correct `Host` with a matching `Origin` → 200; a
  correct `Host`, no `Origin`, but `Sec-Fetch-Site: cross-site` (the
  iframe-navigation bypass shape) → 403; `Sec-Fetch-Site: same-origin` →
  200; a plain `curl` with no headers at all → 200 (unaffected).

