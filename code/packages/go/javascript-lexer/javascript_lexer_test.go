package javascriptlexer

import (
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// ─────────────────────────────────────────────────────────────────────────────
// Generic-grammar tests (version = "")
//
// These tests use the default grammar, which is the superset of all supported
// ECMAScript versions. They confirm that the version-agnostic code path still
// works exactly as it did in v0.1.0.
// ─────────────────────────────────────────────────────────────────────────────

func TestTokenizeJavascript(t *testing.T) {
	source := `let x = 1 + 2;`
	tokens, err := TokenizeJavascript(source, "")
	if err != nil {
		t.Fatalf("Failed to tokenize JavaScript source: %v", err)
	}

	// Expected: KEYWORD(let) NAME(x) EQUALS(=) NUMBER(1) PLUS(+) NUMBER(2) SEMICOLON(;) EOF
	if len(tokens) != 8 {
		t.Fatalf("Expected 8 tokens, got %v", len(tokens))
	}

	if tokens[0].Type != lexer.TokenKeyword || tokens[0].Value != "let" {
		t.Errorf("Expected first token to be KEYWORD 'let', got %v %v", tokens[0].Type, tokens[0].Value)
	}

	if tokens[1].Type != lexer.TokenName || tokens[1].Value != "x" {
		t.Errorf("Expected second token to be NAME 'x', got %v %v", tokens[1].Type, tokens[1].Value)
	}

	if tokens[6].Type != lexer.TokenSemicolon || tokens[6].Value != ";" {
		t.Errorf("Expected semicolon token, got %v %v", tokens[6].Type, tokens[6].Value)
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// Versioned-grammar tests
//
// Each test uses a specific ECMAScript version grammar. We only assert that
// the request does not error and produces a recognisable first token, because
// the exact keyword lists differ per version. The goal is to confirm that the
// file-routing logic reaches the correct grammar file.
// ─────────────────────────────────────────────────────────────────────────────

// TestTokenizeJavascriptVersion_es1 verifies ECMAScript 1 grammar loading.
// ECMAScript 1 (June 1997): the first ISO standard; `var` was the only
// declaration keyword, there was no `let` or `const`.
func TestTokenizeJavascriptVersion_es1(t *testing.T) {
	tokens, err := TokenizeJavascript("var x = 1;", "es1")
	if err != nil {
		t.Fatalf("Failed to tokenize with es1: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword || tokens[0].Value != "var" {
		t.Errorf("Expected KEYWORD 'var', got %v %v", tokens[0].Type, tokens[0].Value)
	}
}

// TestTokenizeJavascriptVersion_es3 verifies ECMAScript 3 grammar loading.
// ECMAScript 3 (December 1999): added regular expressions, try/catch,
// do-while, and switch. This was the first version widely implemented.
func TestTokenizeJavascriptVersion_es3(t *testing.T) {
	tokens, err := TokenizeJavascript("var x = 1;", "es3")
	if err != nil {
		t.Fatalf("Failed to tokenize with es3: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword || tokens[0].Value != "var" {
		t.Errorf("Expected KEYWORD 'var', got %v %v", tokens[0].Type, tokens[0].Value)
	}
}

// TestTokenizeJavascriptVersion_es5 verifies ECMAScript 5 grammar loading.
// ECMAScript 5 (December 2009): added strict mode, JSON.parse/stringify,
// Array.forEach, and Object.defineProperty.
func TestTokenizeJavascriptVersion_es5(t *testing.T) {
	tokens, err := TokenizeJavascript("var x = 1;", "es5")
	if err != nil {
		t.Fatalf("Failed to tokenize with es5: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2015 verifies ECMAScript 2015 grammar loading.
// ES2015 (June 2015): the landmark "ES6" release adding classes, modules,
// arrow functions, let/const, template literals, destructuring, and more.
func TestTokenizeJavascriptVersion_es2015(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2015")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2015: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword || tokens[0].Value != "const" {
		t.Errorf("Expected KEYWORD 'const', got %v %v", tokens[0].Type, tokens[0].Value)
	}
}

// TestTokenizeJavascriptVersion_es2016 verifies ECMAScript 2016 grammar loading.
// ES2016 (June 2016): added the exponentiation operator (**) and
// Array.prototype.includes.
func TestTokenizeJavascriptVersion_es2016(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2016")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2016: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2017 verifies ECMAScript 2017 grammar loading.
// ES2017 (June 2017): introduced async/await, Object.entries/values,
// String.padStart/padEnd, and SharedArrayBuffer.
func TestTokenizeJavascriptVersion_es2017(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2017")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2017: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2018 verifies ECMAScript 2018 grammar loading.
// ES2018 (June 2018): added rest/spread for objects, async iteration,
// Promise.finally, and named capture groups in RegExp.
func TestTokenizeJavascriptVersion_es2018(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2018")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2018: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2019 verifies ECMAScript 2019 grammar loading.
// ES2019 (June 2019): added Array.flat/flatMap, Object.fromEntries,
// optional catch binding, and String.trimStart/trimEnd.
func TestTokenizeJavascriptVersion_es2019(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2019")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2019: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2020 verifies ECMAScript 2020 grammar loading.
// ES2020 (June 2020): added BigInt, optional chaining (?.),
// nullish coalescing (??), Promise.allSettled, and globalThis.
func TestTokenizeJavascriptVersion_es2020(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2020")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2020: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2021 verifies ECMAScript 2021 grammar loading.
// ES2021 (June 2021): added logical assignment (&&=, ||=, ??=),
// numeric separators (1_000_000), and Promise.any.
func TestTokenizeJavascriptVersion_es2021(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2021")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2021: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2022 verifies ECMAScript 2022 grammar loading.
// ES2022 (June 2022): added class fields (public/private), static blocks,
// Array.at(), Object.hasOwn, and top-level await in modules.
func TestTokenizeJavascriptVersion_es2022(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2022")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2022: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2023 verifies ECMAScript 2023 grammar loading.
// ES2023 (June 2023): added Array.findLast/findLastIndex, Symbols as
// WeakMap/WeakSet keys, and Array.toSorted/toReversed/with.
func TestTokenizeJavascriptVersion_es2023(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2023")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2023: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2024 verifies ECMAScript 2024 grammar loading.
// ES2024 (June 2024): added Promise.withResolvers, Object.groupBy,
// ArrayBuffer.resize, RegExp /v flag, and Atomics.waitAsync.
func TestTokenizeJavascriptVersion_es2024(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2024")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2024: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// TestTokenizeJavascriptVersion_es2025 verifies ECMAScript 2025 grammar loading.
// ES2025 (June 2025): the latest stable ECMAScript standard.
func TestTokenizeJavascriptVersion_es2025(t *testing.T) {
	tokens, err := TokenizeJavascript("const x = 1;", "es2025")
	if err != nil {
		t.Fatalf("Failed to tokenize with es2025: %v", err)
	}
	if tokens[0].Type != lexer.TokenKeyword {
		t.Errorf("Expected KEYWORD token, got %v", tokens[0].Type)
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// Error-path tests
// ─────────────────────────────────────────────────────────────────────────────

// TestTokenizeJavascriptUnknownVersion confirms that an unrecognised version
// string returns an error rather than silently falling back to another grammar.
// This prevents silent misbehaviour when a caller makes a typo.
func TestTokenizeJavascriptUnknownVersion(t *testing.T) {
	_, err := TokenizeJavascript("let x = 1;", "es99")
	if err == nil {
		t.Fatal("Expected error for unknown version, got nil")
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// Unterminated template substitutions (issue #21923)
//
// In es2015–es2025, TEMPLATE_HEAD (`${`) switches the lexer into the flat
// `template` mode. There a `}` is first tried as TEMPLATE_MIDDLE or
// TEMPLATE_TAIL, and both patterns scan forward for a backtick or another `${`.
// In an unterminated template neither exists, so each attempt reads to the end
// of the input, fails, and the `}` falls back to RBRACE.
//
// The grammars answer that bare RBRACE with `set-mode div`, which leaves the
// template modes. Without that transition the lexer stayed in `template` and
// repeated the forward scan at every later `}`, so `${ followed by n braces
// cost O(n²): es2025 took 1.25 s for 8,000 braces before the fix and 3 ms after.
//
//	input:  `${ } } } ... }        (n closing braces)
//	tokens: TEMPLATE_HEAD, RBRACE × n, EOF
//
// The deterministic check is the mode after the bare RBRACE. In `div` a `/`
// lexes as SLASH; had the lexer stayed in `template` (which inherits the
// default patterns, where REGEX precedes SLASH) `/x/` would lex as one REGEX.
// The timing check backs it up with bounds far from both complexity classes.
// ─────────────────────────────────────────────────────────────────────────────

// esModeVersions lists the editions whose embedded grammar applies lexer-mode
// transitions. Only those can reach the `template` modes at all.
func esModeVersions(t *testing.T) []string {
	t.Helper()
	var versions []string
	for _, v := range []string{"es2015", "es2016", "es2017", "es2018", "es2019", "es2020", "es2021", "es2022", "es2023", "es2024", "es2025"} {
		if len(VersionedTokenGrammars[v].Transitions) > 0 {
			versions = append(versions, v)
		}
	}
	if len(versions) == 0 {
		t.Fatal("no embedded ES grammar carries lexer-mode transitions")
	}
	return versions
}

// tokenTypes renders a token stream as its effective type names.
func tokenTypes(tokens []lexer.Token) string {
	names := make([]string, len(tokens))
	for i, tok := range tokens {
		names[i] = tok.EffectiveTypeName()
	}
	return strings.Join(names, " ")
}

// TestTokenizeJavascriptBareRbraceLeavesTemplateMode checks, without a clock,
// that a `}` which is not a TEMPLATE_MIDDLE/TAIL moves the lexer to `div`.
func TestTokenizeJavascriptBareRbraceLeavesTemplateMode(t *testing.T) {
	for _, v := range esModeVersions(t) {
		for _, src := range []string{"`${ } /x/", "`${ a } /x/"} {
			tokens, err := TokenizeJavascript(src, v)
			if err != nil {
				t.Fatalf("%s %q: %v", v, src, err)
			}
			want := "TEMPLATE_HEAD RBRACE SLASH NAME SLASH EOF"
			if src == "`${ a } /x/" {
				want = "TEMPLATE_HEAD NAME RBRACE SLASH NAME SLASH EOF"
			}
			if got := tokenTypes(tokens); got != want {
				t.Errorf("%s %q:\n got  %s\n want %s (a REGEX here means the bare RBRACE stayed in a template mode)", v, src, got, want)
			}
		}
	}
}

// TestTokenizeJavascriptValidTemplatesStillLex is the positive control: the
// transition must not change templates whose `}` closes a substitution.
func TestTokenizeJavascriptValidTemplatesStillLex(t *testing.T) {
	cases := []struct{ src, want string }{
		{"`${a}`", "TEMPLATE_HEAD NAME TEMPLATE_TAIL EOF"},
		{"`${}`", "TEMPLATE_HEAD TEMPLATE_TAIL EOF"},
		{"`x${a}y${b}z`", "TEMPLATE_HEAD NAME TEMPLATE_MIDDLE NAME TEMPLATE_TAIL EOF"},
		{"`${a}${b}`", "TEMPLATE_HEAD NAME TEMPLATE_MIDDLE NAME TEMPLATE_TAIL EOF"},
		{"`${a}` / 2", "TEMPLATE_HEAD NAME TEMPLATE_TAIL SLASH NUMBER EOF"},
		{"x = `${a}`; y = /re/g", "NAME EQUALS TEMPLATE_HEAD NAME TEMPLATE_TAIL SEMICOLON NAME EQUALS REGEX EOF"},
		{"f`x${a}y`", "NAME TEMPLATE_HEAD NAME TEMPLATE_TAIL EOF"},
	}
	for _, v := range esModeVersions(t) {
		for _, c := range cases {
			tokens, err := TokenizeJavascript(c.src, v)
			if err != nil {
				t.Fatalf("%s %q: %v", v, c.src, err)
			}
			if got := tokenTypes(tokens); got != c.want {
				t.Errorf("%s %q:\n got  %s\n want %s", v, c.src, got, c.want)
			}
		}
	}
}

// lexUnterminatedSubstitution lexes `${ followed by n braces, checks the
// token stream, and returns how long the lexing took.
func lexUnterminatedSubstitution(t *testing.T, version string, n int) time.Duration {
	t.Helper()
	src := "`${" + strings.Repeat("}", n)
	start := time.Now()
	tokens, err := TokenizeJavascript(src, version)
	elapsed := time.Since(start)
	if err != nil {
		t.Fatalf("%s n=%d: %v", version, n, err)
	}
	if len(tokens) != n+2 {
		t.Fatalf("%s n=%d: want %d tokens (TEMPLATE_HEAD, %d RBRACE, EOF), got %d", version, n, n+2, n, len(tokens))
	}
	if got := tokens[0].EffectiveTypeName(); got != "TEMPLATE_HEAD" || tokens[0].Value != "`${" {
		t.Fatalf("%s: want TEMPLATE_HEAD \"`${\" first, got %s %q", version, got, tokens[0].Value)
	}
	for i := 1; i <= n; i++ {
		if got := tokens[i].EffectiveTypeName(); got != "RBRACE" {
			t.Fatalf("%s: want RBRACE at token %d, got %s %q", version, i, got, tokens[i].Value)
		}
	}
	if tokens[n+1].Type != lexer.TokenEOF {
		t.Fatalf("%s: want EOF last, got %v", version, tokens[n+1].Type)
	}
	return elapsed
}

// TestTokenizeJavascriptUnterminatedSubstitutionIsLinear lexes `${ followed by
// 100,000 braces in every edition and requires it to finish in linear time.
//
// Linear lexing of 100,000 braces takes about 35 ms here; the quadratic retry
// would take minutes. A 20,000-brace probe runs first so a regression fails in
// seconds rather than running into the test timeout: linear is about 7 ms
// there and quadratic about 8 s, against a 2 s bound. The 100,000-brace bound
// of 10 s is roughly 300× linear and 20× below quadratic.
func TestTokenizeJavascriptUnterminatedSubstitutionIsLinear(t *testing.T) {
	for _, v := range []string{"es2015", "es2016", "es2017", "es2018", "es2019", "es2020", "es2021", "es2022", "es2023", "es2024", "es2025"} {
		probe := lexUnterminatedSubstitution(t, v, 20_000)
		if probe > 2*time.Second {
			t.Fatalf("%s: 20,000 braces took %v; want under 2s (quadratic template retry?)", v, probe)
		}
		full := lexUnterminatedSubstitution(t, v, 100_000)
		t.Logf("%s: 20,000 braces %v, 100,000 braces %v", v, probe, full)
		if full > 10*time.Second {
			t.Errorf("%s: 100,000 braces took %v; want under 10s (quadratic template retry?)", v, full)
		}
	}
}
