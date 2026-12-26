### Changed — Register the CSS pipeline changelogs for sharding

Split the `css-lexer`, `css-parser`, `html-to-layout` and `wasm/css-parser`
changelogs into `CHANGELOG.d/`, so concurrent CSS fixes add separate files
(issue 23118).

