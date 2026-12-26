## [Unreleased] - Styles ship as a stylesheet file

- The build now writes the compiled Lattice CSS to `dist/assets/*.css` and links
  it from `index.html`. The JavaScript no longer carries the CSS or creates a
  `<style>` element. The CSS is byte-identical to before.
- The stylesheet still `@import`s Google Fonts, so a self-only
  Content-Security-Policy needs an entry for it (the build now warns).
  Self-hosting the fonts is a follow-up.
- `BUILD` runs `check-dist` on the built output.

