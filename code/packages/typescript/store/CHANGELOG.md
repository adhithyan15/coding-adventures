# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.

## [0.1.0] - Unreleased

- **Security:** `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

### Added

- `Store<S>` class — Flux-like event-driven state store with dispatch, subscribe,
  and getState. Supports middleware for side effects (logging, persistence).
- `useStore<S>(store)` — React hook using useSyncExternalStore for correct
  concurrent-mode integration. Subscribes on mount, unsubscribes on unmount.
- Action, Reducer, Listener, Middleware types — full TypeScript definitions
  with literate-programming documentation of the Flux pattern.
- Middleware chain — first-added runs outermost. Call next() to continue,
  skip next() to swallow the action.
- 15+ unit tests: store dispatch, subscribe, unsubscribe, middleware order,
  middleware swallowing, re-entrant dispatch, React hook rendering.
