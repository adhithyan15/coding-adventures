package lexer

// Real grammars for the F12 tests and benchmarks
// ==============================================
//
// The F12 suites run the shared grammars under code/grammars, read at test
// time. A few es20xx patterns use JavaScript's `\uXXXX` escape, which Go's
// regexp spells `\x{XXXX}` (the generated javascript-lexer grammar data drops
// those characters instead). esGrammar rewrites the escape in regex patterns
// only, which keeps every pattern's meaning, so the F12 tests see the real
// es2025 modes and rules rather than a hand-trimmed copy.

import (
	"os"
	"path/filepath"
	"regexp"
	"testing"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
)

// grammarsDir is code/grammars, relative to this package.
const grammarsDir = "../../../grammars"

var jsUnicodeEscape = regexp.MustCompile(`\\u([0-9a-fA-F]{4})`)

// goRegexPattern rewrites JavaScript `\uXXXX` escapes as Go's `\x{XXXX}`.
func goRegexPattern(p string) string {
	return jsUnicodeEscape.ReplaceAllString(p, `\x{$1}`)
}

// loadTokenGrammar reads code/grammars/<rel>, parses it and adapts its regex
// patterns for Go (see goRegexPattern). It skips the test if the file is not
// checked out.
func loadTokenGrammar(tb testing.TB, rel string) *grammartools.TokenGrammar {
	tb.Helper()
	data, err := os.ReadFile(filepath.Join(grammarsDir, rel))
	if err != nil {
		tb.Skipf("grammar %s not available: %v", rel, err)
	}
	g, err := grammartools.ParseTokenGrammar(string(data))
	if err != nil {
		tb.Fatalf("parse %s: %v", rel, err)
	}
	adapt := func(defs []grammartools.TokenDefinition) {
		for i := range defs {
			if defs[i].IsRegex {
				defs[i].Pattern = goRegexPattern(defs[i].Pattern)
			}
		}
	}
	adapt(g.Definitions)
	adapt(g.SkipDefinitions)
	for _, grp := range g.Groups {
		adapt(grp.Definitions)
	}
	return g
}

// compileTokenGrammar is loadTokenGrammar followed by Compile.
func compileTokenGrammar(tb testing.TB, rel string) *Compiled {
	tb.Helper()
	c, err := Compile(loadTokenGrammar(tb, rel))
	if err != nil {
		tb.Fatalf("compile %s: %v", rel, err)
	}
	return c
}
