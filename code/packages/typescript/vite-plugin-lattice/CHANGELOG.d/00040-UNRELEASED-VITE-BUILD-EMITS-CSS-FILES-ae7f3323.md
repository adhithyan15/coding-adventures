## [Unreleased] - vite build emits .css files

- In `vite build` each `.lattice` import becomes a real `.css` asset linked from
  `index.html`, holding the compiler's output unchanged. It no longer becomes
  JavaScript that appends a `<style>`. Development and vitest still inject, for
  HMR.
- **Breaking for builds:** the built module has no default export; importing a
  stylesheet's text fails the build.
- Relative `url()` and `@import` targets are not rewritten; the plugin warns.
- Fixed: two stylesheets transformed at once each started a compiler server and
  one was never closed, so the build process did not exit.
- `check-dist` also fails on an inline `<style>` in built HTML and on the
  dev-mode style injector in built JavaScript.

