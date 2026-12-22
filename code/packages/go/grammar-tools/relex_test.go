package grammartools

// Tests for the F12 `relex:` section of .grammar files (relex.go).
//
// A relex rule says: when the grammar expects TARGET and the lexer's first
// guess produced one of FROM, lex that token again in MODE. grammar-tools
// parses the section, validates it against the .tokens file, and emits it
// into the generated Go grammar. Grammars without the section are unchanged,
// byte for byte. Ported from the TypeScript T2 suite (tests/relex.test.ts)
// and the Rust grammar-tools tests (src/relex.rs).

import (
	"fmt"
	"go/format"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

const relexRules = "program = { expr } ;\nexpr = NAME { SLASH NAME } | REGEX ;"

const relexTokens = "NAME = /[a-z]+/\nREGEX = /\\/[^\\/]+\\//\nSLASH = /\\//\ngroup div:\n  SLASH = /\\//\n"

func mustParseGrammar(t *testing.T, src string) *ParserGrammar {
	t.Helper()
	g, err := ParseParserGrammar(src)
	if err != nil {
		t.Fatalf("ParseParserGrammar: %v", err)
	}
	return g
}

func TestRelexReadsTargetSourcesAndModeKeepingLineNumbers(t *testing.T) {
	g := mustParseGrammar(t, strings.Join([]string{
		"relex:",
		"  SLASH from REGEX in mode div   # after a NAME",
		"",
		"  # a comment line",
		"  REGEX from SLASH|SLASH_EQUALS in mode default",
		relexRules,
	}, "\n"))
	want := []RelexRule{
		{Target: "SLASH", From: []string{"REGEX"}, Mode: "div", LineNumber: 2},
		{Target: "REGEX", From: []string{"SLASH", "SLASH_EQUALS"}, Mode: "default", LineNumber: 5},
	}
	if !reflect.DeepEqual(g.Relex, want) {
		t.Fatalf("relex = %#v", g.Relex)
	}
	if len(g.Rules) != 2 || g.Rules[0].LineNumber != 6 || g.Rules[1].LineNumber != 7 {
		t.Fatalf("rules = %#v", g.Rules)
	}
}

func TestRelexSectionEndsAtTheFirstRuleInColumnZero(t *testing.T) {
	g := mustParseGrammar(t, strings.Join([]string{
		"program = { expr } ;",
		"relex:\t ",
		"\tSLASH from REGEX in mode div",
		"expr = NAME",
		"     | REGEX ;",
	}, "\n"))
	if len(g.Relex) != 1 || len(g.Rules) != 2 || g.Rules[1].Name != "expr" {
		t.Fatalf("relex %#v rules %#v", g.Relex, g.Rules)
	}
}

func TestRelexAbsentAndEmptySections(t *testing.T) {
	// Without the section: nil, exactly as before F12.
	if g := mustParseGrammar(t, relexRules+"\n# relex: in a comment\n"); g.Relex != nil {
		t.Fatalf("no section: Relex = %#v, want nil", g.Relex)
	}
	// An empty section is a section: empty, not nil.
	if g := mustParseGrammar(t, "relex:\n"+relexRules); g.Relex == nil || len(g.Relex) != 0 {
		t.Fatalf("empty section: Relex = %#v", g.Relex)
	}
	// An indented `relex:` is not a section: the EBNF parser refuses it.
	if _, err := ParseParserGrammar("  relex:\n" + relexRules); err == nil {
		t.Fatal("indented relex: was accepted")
	}
}

func TestRelexRefusesEveryMalformedLine(t *testing.T) {
	cases := []struct{ line, why string }{
		{"SLASH REGEX in mode div", "no 'from' after the target"},
		{"SLASH", "no 'from' after the target"},
		{"SLASH from REGEX", "no 'in mode MODE' at the end"},
		{"SLASH from REGEX in div", "no 'in mode MODE' at the end"},
		{"SLASH from REGEX in mode", "no 'in mode MODE' at the end"},
		{"SLASH from REGEX in mode div extra", "no 'in mode MODE' at the end"},
		{"SLASH from in mode div", "no 'in mode MODE' at the end"},
		{"slash from REGEX in mode div", "'slash' is not a terminal name"},
		{"SLASH from regex in mode div", "'regex' is not a terminal name"},
		{"9SLASH from REGEX in mode div", "'9SLASH' is not a terminal name"},
		{"SLASH from REGEX in mode 9div", "'9div' is not a mode name"},
		{"SLASH from REGEX in mode d-v", "'d-v' is not a mode name"},
		{"SLASH from REGEX NAME in mode div", "sources must be separated by '|'"},
		{"SLASH from REGEX | in mode div", "a source list cannot end with '|'"},
		{"SLASH from REGEX | REGEX in mode div", "'REGEX' is listed twice"},
		{"SLASH from SLASH | REGEX in mode div", "'SLASH' cannot be re-read as itself"},
		{"LEX_ERROR from REGEX in mode div", "'LEX_ERROR' cannot take part in a relex rule"},
		{"SLASH from EOF in mode div", "'EOF' cannot take part in a relex rule"},
	}
	for _, c := range cases {
		_, err := ParseParserGrammar("relex:\n  " + c.line + "\n" + relexRules)
		if err == nil {
			t.Errorf("%q: accepted", c.line)
			continue
		}
		want := fmt.Sprintf("Line 2: %s (%s); %s", RelexMalformedMessage, c.why, RelexExpectedShape)
		if err.Error() != want {
			t.Errorf("%q:\n got %q\nwant %q", c.line, err.Error(), want)
		}
	}
}

func TestRelexRefusesSecondSectionsAndDuplicatePairs(t *testing.T) {
	for _, src := range []string{
		"relex:\n  SLASH from REGEX in mode div\nrelex:\n" + relexRules,
		"relex:\nprogram = NAME ;\nrelex:\n",
	} {
		_, err := ParseParserGrammar(src)
		if err == nil || err.Error() != "Line 3: "+RelexDuplicateSectionMessage {
			t.Errorf("%q: %v", src, err)
		}
	}
	// The mode to use would depend on rule order: refuse instead.
	_, err := ParseParserGrammar("relex:\n  SLASH from REGEX in mode div\n  SLASH from NAME | REGEX in mode other\n" + relexRules)
	if err == nil || err.Error() != "Line 3: Relex rule for SLASH from REGEX already declared on line 2" {
		t.Fatalf("duplicate pair: %v", err)
	}
	// Different targets may share a source.
	mustParseGrammar(t, "relex:\n  A from B in mode m\n  C from B in mode n\n"+relexRules)
}

func TestRelexEnforcesTheCaps(t *testing.T) {
	sources := make([]string, MaxRelexFrom+1)
	for i := range sources {
		sources[i] = fmt.Sprintf("T%d", i)
	}
	_, err := ParseParserGrammar("relex:\n  X from " + strings.Join(sources, " | ") + " in mode m\n" + relexRules)
	if err == nil || !strings.Contains(err.Error(), "(more than 64 sources)") {
		t.Fatalf("too many sources: %v", err)
	}
	// Negative control: exactly MaxRelexFrom sources are accepted.
	g := mustParseGrammar(t, "relex:\n  X from "+strings.Join(sources[:MaxRelexFrom], " | ")+" in mode m\n"+relexRules)
	if len(g.Relex[0].From) != MaxRelexFrom {
		t.Fatalf("at the source cap: %d", len(g.Relex[0].From))
	}

	var lines strings.Builder
	for i := 0; i <= MaxRelexRules; i++ {
		fmt.Fprintf(&lines, "  X%d from Y in mode m\n", i)
	}
	all := lines.String()
	_, err = ParseParserGrammar("relex:\n" + all + relexRules)
	if err == nil || err.Error() != fmt.Sprintf("Line %d: Too many relex rules (max 4096)", MaxRelexRules+2) {
		t.Fatalf("too many rules: %v", err)
	}
	// Negative control: exactly MaxRelexRules rules are accepted.
	atCap := all[:strings.LastIndex(strings.TrimSuffix(all, "\n"), "\n")+1]
	if g := mustParseGrammar(t, "relex:\n"+atCap+relexRules); len(g.Relex) != MaxRelexRules {
		t.Fatalf("at the rule cap: %d", len(g.Relex))
	}

	// The pair cap: 64 rules of 64 sources each is exactly MaxRelexPairs,
	// one more source on a 65th rule is over it (#22360).
	var pairs strings.Builder
	for i := 0; i < MaxRelexPairs/MaxRelexFrom; i++ {
		fmt.Fprintf(&pairs, "  X%d from %s in mode m\n", i, strings.Join(sources[:MaxRelexFrom], " | "))
	}
	atPairCap := pairs.String()
	if g := mustParseGrammar(t, "relex:\n"+atPairCap+relexRules); len(g.Relex) != MaxRelexPairs/MaxRelexFrom {
		t.Fatalf("at the pair cap: %d rules", len(g.Relex))
	}
	_, err = ParseParserGrammar("relex:\n" + atPairCap + "  Z from T0 in mode m\n" + relexRules)
	if err == nil || err.Error() != fmt.Sprintf("Line %d: Too many relex (target, from) pairs (max 4096)", MaxRelexPairs/MaxRelexFrom+2) {
		t.Fatalf("too many pairs: %v", err)
	}

	long := "  X from " + strings.Repeat("Y", MaxRelexLine) + " in mode m"
	_, err = ParseParserGrammar("relex:\n" + long + "\n" + relexRules)
	if err == nil || err.Error() != "Line 2: Relex rule longer than 4096 bytes" {
		t.Fatalf("long line: %v", err)
	}
	// Negative control: a line of exactly MaxRelexLine bytes (after trimming)
	// is read.
	exact := "X from Y in mode " + strings.Repeat("m", MaxRelexLine-len("X from Y in mode "))
	if g := mustParseGrammar(t, "relex:\n  "+exact+"\n"+relexRules); len(g.Relex[0].Mode) == 0 {
		t.Fatal("line at the cap was not read")
	}
}

func TestRelexLongHostileLineIsLinear(t *testing.T) {
	// The most sources a capped line can hold, every one distinct: the
	// duplicate check is a set, so this is a few thousand map operations.
	var b strings.Builder
	b.WriteString("X from ")
	for i := 0; b.Len() < MaxRelexLine-40; i++ {
		fmt.Fprintf(&b, "T%d | ", i)
	}
	b.WriteString("Z in mode m")
	_, err := ParseParserGrammar("relex:\n  " + b.String() + "\n" + relexRules)
	if err == nil || !strings.Contains(err.Error(), "more than 64 sources") {
		t.Fatalf("hostile line: %v", err)
	}
}

func TestValidateParserGrammarReportsUndefinedRelexTokens(t *testing.T) {
	g := mustParseGrammar(t, "relex:\n  SLASH from REGEX | NOPE in mode div\n"+relexRules)
	issues := ValidateParserGrammar(g, map[string]bool{"NAME": true, "REGEX": true, "SLASH": true})
	if !reflect.DeepEqual(issues, []string{"Line 2: Relex rule names undefined token 'NOPE'"}) {
		t.Fatalf("issues = %#v", issues)
	}
	// Without a token set there is nothing to check against.
	if issues := ValidateParserGrammar(g, nil); len(issues) != 0 {
		t.Fatalf("issues without token names = %#v", issues)
	}
}

func TestCrossValidateChecksRelexTokensAndModes(t *testing.T) {
	tokens, err := ParseTokenGrammar(relexTokens)
	if err != nil {
		t.Fatal(err)
	}
	errorsOf := func(issues []string) []string {
		var out []string
		for _, i := range issues {
			if strings.HasPrefix(i, "Error") {
				out = append(out, i)
			}
		}
		return out
	}
	good := mustParseGrammar(t, "relex:\n  SLASH from REGEX in mode div\n  REGEX from SLASH in mode default\n"+relexRules)
	if e := errorsOf(CrossValidate(tokens, good)); len(e) != 0 {
		t.Fatalf("good grammar: %#v", e)
	}
	bad := mustParseGrammar(t, "relex:\n  SLASH from MISSING in mode nowhere\n"+relexRules)
	want := []string{
		"Error: Relex rule (line 2) names token 'MISSING' which is not defined in the tokens file",
		"Error: Relex rule (line 2) names lexer mode 'nowhere' which is not a group in the tokens file",
	}
	if e := errorsOf(CrossValidate(tokens, bad)); !reflect.DeepEqual(e, want) {
		t.Fatalf("bad grammar: %#v", e)
	}
	// A name that is a method or field of something in Go, not a group.
	odd := mustParseGrammar(t, "relex:\n  SLASH from REGEX in mode Definitions\n"+relexRules)
	if e := errorsOf(CrossValidate(tokens, odd)); len(e) != 1 || !strings.Contains(e[0], "'Definitions'") {
		t.Fatalf("odd mode: %#v", e)
	}
}

func TestCompileParserGrammarEmitsRelexRules(t *testing.T) {
	g := mustParseGrammar(t, "relex:\n  SLASH from REGEX | NAME in mode div\n"+relexRules)
	out := CompileParserGrammar(g, "toy.grammar", "toy")
	want := "\tRelex: []gt.RelexRule{\n\t\t{Target: `SLASH`, From: []string{`REGEX`, `NAME`}, Mode: `div`, LineNumber: 2},\n\t},\n}\n"
	if !strings.Contains(strings.ReplaceAll(out, "Relex:   ", "Relex: "), want) {
		t.Fatalf("generated:\n%s", out)
	}
	assertGoParses(t, out)

	empty := CompileParserGrammar(mustParseGrammar(t, "relex:\n"+relexRules), "", "toy")
	if !strings.Contains(empty, "\tRelex:   []gt.RelexRule{},\n") {
		t.Fatalf("empty section:\n%s", empty)
	}
	assertGoParses(t, empty)

	none := CompileParserGrammar(mustParseGrammar(t, relexRules), "", "toy")
	if strings.Contains(none, "Relex") {
		t.Fatalf("no section, but Relex emitted:\n%s", none)
	}
	assertGoParses(t, none)
}

// assertGoParses checks that generated code is syntactically valid Go. (The
// generator's layout is not gofmt's: nested rule bodies never were.)
func assertGoParses(t *testing.T, src string) {
	t.Helper()
	if _, err := format.Source([]byte(src)); err != nil {
		t.Fatalf("generated code does not parse: %v\n%s", err, src)
	}
}

// TestCompileParserGrammarRelexRoundTrips compiles and runs the generated
// file, so the emitted literal must evaluate to exactly the parsed grammar.
func TestCompileParserGrammarRelexRoundTrips(t *testing.T) {
	if testing.Short() {
		t.Skip("builds a program")
	}
	goBin, err := exec.LookPath("go")
	if err != nil {
		t.Skip("no go toolchain")
	}
	here, err := filepath.Abs(".")
	if err != nil {
		t.Fatal(err)
	}
	for _, src := range []string{
		"relex:\n  SLASH from REGEX | NAME in mode div\n  REGEX from SLASH in mode default\n" + relexRules,
		"relex:\n" + relexRules,
		relexRules,
	} {
		g := mustParseGrammar(t, src)
		dir := t.TempDir()
		gen := CompileParserGrammar(g, "toy.grammar", "main")
		main := "package main\n\nimport \"fmt\"\n\nfunc main() { fmt.Printf(\"%#v|%v\", ParserGrammarData.Relex, ParserGrammarData.Relex == nil) }\n"
		mod := "module roundtrip\n\ngo 1.22\n\nrequire github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools v0.0.0\n\n" +
			"replace github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools => " + here + "\n"
		for name, body := range map[string]string{"grammar.go": gen, "main.go": main, "go.mod": mod} {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(body), 0o600); err != nil {
				t.Fatal(err)
			}
		}
		cmd := exec.Command(goBin, "run", "-mod=mod", ".")
		cmd.Dir = dir
		cmd.Env = append(os.Environ(), "GOFLAGS=-mod=mod", "GOWORK=off", "GOPROXY=off")
		out, err := cmd.CombinedOutput()
		if err != nil {
			t.Fatalf("go run: %v\n%s", err, out)
		}
		want := fmt.Sprintf("%#v|%v", g.Relex, g.Relex == nil)
		if string(out) != want {
			t.Fatalf("round trip:\n got %s\nwant %s", out, want)
		}
	}
}

func TestRelexNamePredicates(t *testing.T) {
	for word, want := range map[string][2]bool{
		"":      {false, false},
		"A_1":   {true, true},
		"_X":    {true, true},
		"div":   {false, true},
		"1A":    {false, false},
		"A-B":   {false, false},
		"É":     {false, false},
		"div_2": {false, true},
	} {
		if got := [2]bool{isRelexTerminal(word), isRelexMode(word)}; got != want {
			t.Errorf("%q: terminal/mode = %v, want %v", word, got, want)
		}
	}
}
