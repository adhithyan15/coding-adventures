## Unreleased

### Fixed
- The last declaration of a block may omit its `;` (`p{color:red}`), and `;;`
  is an empty declaration (#23091, #23119). Before, either one refused the
  whole stylesheet.
- `.a .b` is a descendant selector. It parsed as `.a.b`, and `div .a` as
  `div.a`. A comment with no whitespace (`.a/**/.b`) does not separate
  compounds.

### Security
- The lexer's size limits apply to every parse.

### Added
- Round-trip, token-conservation, depth-limit and fuzz tests, and a Warrant
  file, `code/specs/css-parser.warrant`.

- `CssParserOptions` and `try_create_css_parser_with_options`.
