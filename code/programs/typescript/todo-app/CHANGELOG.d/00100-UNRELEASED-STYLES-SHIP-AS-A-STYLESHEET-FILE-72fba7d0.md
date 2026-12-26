## [Unreleased] - Styles ship as a stylesheet file

- The build now writes the compiled Lattice CSS to `dist/assets/*.css` and links
  it from `index.html`. The JavaScript no longer carries the CSS or creates a
  `<style>` element, so a `default-src 'self'` policy does not block it. The CSS
  is byte-identical to before.
- `BUILD` runs `check-dist`. `*.lattice` is declared without a default export.

