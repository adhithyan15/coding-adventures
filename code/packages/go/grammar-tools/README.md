# Grammar Tools (Go Port)

Parses explicit configurations defining token types and EBNF recursions converting strings natively to parsing structures efficiently wrapping architectures safely resolving languages automatically bridging mappings precisely.

## F12: the `relex:` section

A `.grammar` file may declare how the parser corrects the lexer's first guess
about a context-dependent token (spec
[F12](../../../specs/F12-parser-driven-lexical-goals.md)):

```text
relex:
  SLASH  from REGEX                 in mode div
  REGEX  from SLASH | SLASH_EQUALS  in mode default
program = { expr } ;
expr    = NAME { SLASH NAME } | REGEX ;
```

"When the grammar expects `SLASH` and finds a `REGEX`, lex that token again in
lexer mode `div`." The rules land in `ParserGrammar.Relex` (nil when the file
has no section):

```go
g, err := grammartools.ParseParserGrammar(src)
// g.Relex[0] == RelexRule{Target: "SLASH", From: []string{"REGEX"}, Mode: "div", LineNumber: 2}
issues := grammartools.CrossValidate(tokenGrammar, g) // unknown tokens or modes are errors
code := grammartools.CompileParserGrammar(g, "toy.grammar", "toy") // emits Relex: too
```

Only the parser package's lazy `GrammarParser` (built over a resumable lexer
with `parser.NewGrammarParserWithLexer`) applies the rules; a parser over a
token slice ignores them. Malformed lines, a second section, a pair declared
twice and the caps (`MaxRelexRules`, `MaxRelexFrom`, `MaxRelexLine`, and
`MaxRelexPairs`, 4096 (target, from) pairs in all) are
refused with `Line N: …` errors whose texts are exported constants.
