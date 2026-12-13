- Compile the design tokens from Lattice (FM04 9.7, issue #21011). `tokens.lattice`
  (Lattice variables and one mixin) replaces the `:root` token block and the
  dark-scheme override that opened `products.css`; `site-styles.ts` compiles it
  with `forme-style-lattice` and puts it in front of `products.css`. The emitted
  rules are the same; `styles.test.ts` compares them to the original, selectors
  and order included. A Lattice error fails the build with file, line and column. The style reader only
  opens the configured CSS and Lattice files, and the closing-style-tag guard is
  case-insensitive.
