package lexer

// F12 benchmarks: Tokenize on grammars with F10 transitions
// =========================================================
//
// F12 moved the group stack onto a persistent (structure-sharing) list so a
// snapshot costs O(1). These benchmarks watch that the move did not slow down
// Tokenize on the grammars whose transitions change mode on almost every
// token (es2025, the real strace grammar), and compare pulling the same
// tokens one at a time through NextTokenInMode.
//
//	go test -run xxx -bench F12 -benchtime 2s

import (
	"strings"
	"testing"
)

// es2025BenchSource is ordinary modern JavaScript: divisions, regexes,
// arrows and comments, so the default/div set-mode toggle fires on almost
// every token. (Template substitutions are left out: Go's Tokenize does not
// yet lex es2025's `${...}` closers; see the F12 test suite.)
var es2025BenchSource = strings.Repeat(
	"const r = a / b / c; x = /ab+c/g.test(s);\n"+
		"let u = `plain` / d; if (u) /re/.exec(y); else z = w / 3;\n"+
		"function g(p, q) { return p.map((v) => v * 2 + q) / 3; } // done\n", 200)

func BenchmarkF12TokenizeES2025(b *testing.B) {
	c := compileTokenGrammar(b, "ecmascript/es2025.tokens")
	b.SetBytes(int64(len(es2025BenchSource)))
	b.ReportAllocs()
	b.ResetTimer()
	for i := 0; i < b.N; i++ {
		if _, err := c.Tokenize(es2025BenchSource); err != nil {
			b.Fatal(err)
		}
	}
}

func BenchmarkF12TokenizeStraceRealPerLine(b *testing.B) {
	c := compileTokenGrammar(b, "strace/strace.tokens")
	b.SetBytes(totalBytes(straceLikeLines))
	b.ReportAllocs()
	b.ResetTimer()
	for i := 0; i < b.N; i++ {
		for _, s := range straceLikeLines {
			if _, err := c.Tokenize(s); err != nil {
				b.Fatal(err)
			}
		}
	}
}
