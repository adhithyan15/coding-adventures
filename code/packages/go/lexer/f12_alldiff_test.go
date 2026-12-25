package lexer

// F12 equivalence over every grammar
// ==================================
//
// f12_incremental_test.go checks hand-picked grammars. This file checks EVERY
// standard-mode .tokens file under code/grammars that Go's regexp can compile
// (with the `\uXXXX` adaptation of f12_grammars_test.go): pulling
// NextTokenInMode("") until EOF must give exactly Tokenize's tokens, or, where
// Tokenize fails, its tokens up to the failure followed by one LEX_ERROR and
// EOF (checkPullMatchesTokenize). Each input is also re-lexed from random
// restore points (checkRestoresEverywhere).
//
// Inputs are the generic samples of the legacy differential test, samples
// built from each grammar's own literals and keywords, and random mutations
// of both. Cost control mirrors compiled_alldiff_test.go:
//
//   - default:            every grammar, 2 mutations per sample
//   - -short:             every 8th grammar, 1 mutation per sample
//   - LEXER_FULL_DIFF=1:  every grammar, 10 mutations per sample

import (
	"math/rand"
	"os"
	"path/filepath"
	"strings"
	"testing"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
)

func TestF12AllGrammarsPullMatchesTokenize(t *testing.T) {
	files, _ := filepath.Glob(filepath.Join(grammarsDir, "*", "*.tokens"))
	more, _ := filepath.Glob(filepath.Join(grammarsDir, "*", "*", "*.tokens"))
	files = append(files, more...)
	if len(files) == 0 {
		t.Skip("no grammars found")
	}

	mutations, stride := 2, 1
	switch {
	case os.Getenv("LEXER_FULL_DIFF") != "":
		mutations = 10
	case testing.Short():
		mutations, stride = 1, 8
	}

	var generic []string
	for _, gc := range diffCases {
		generic = append(generic, gc.samples...)
	}
	generic = append(generic, straceLikeLines...)
	generic = append(generic,
		"fn main() { let s = r#\"a\"#; let c = 'a'; /* c */ // d\n 1.0e3 0xff b'x' }\n",
		"`a ${b + `c${d}`} e` /re/g x = 1 / 2; <div a=\"b\">t</div>\n",
		"é\xff\"unterminated", "'''abc''' \"\"\"x\"\"\"", strings.Repeat(`'\`, 50))

	grammars, comparisons, restores := 0, 0, 0
	for fi, f := range files {
		if fi%stride != 0 {
			continue
		}
		rel, _ := filepath.Rel(grammarsDir, f)
		data, err := os.ReadFile(f)
		if err != nil {
			continue
		}
		if _, err := grammartools.ParseTokenGrammar(string(data)); err != nil {
			continue
		}
		g := loadTokenGrammar(t, rel)
		if g.Mode == "indentation" || g.Mode == "layout" {
			continue // refused by the incremental API (see the refusal tests)
		}
		c, err := Compile(g)
		if err != nil {
			continue // Go's regexp cannot express it
		}
		grammars++
		var lits []string
		for _, d := range allDefinitions(g) {
			if !d.IsRegex {
				lits = append(lits, d.Pattern)
			}
		}
		samples := append([]string{}, generic...)
		samples = append(samples, strings.Join(lits, " "), strings.Join(lits, "\n  "))
		for _, kw := range g.Keywords {
			samples = append(samples, kw+" "+strings.ToUpper(kw)+" x"+kw)
		}
		r := rand.New(rand.NewSource(int64(fi)))
		bad := 0
		for _, s := range samples {
			for i := 0; i <= mutations && bad < 2; i++ {
				src := s
				if i > 0 {
					src = mutate(r, s)
				}
				comparisons++
				if err := checkPullMatchesTokenize(c, src); err != nil {
					t.Errorf("%s: %v\ninput: %q", rel, err, src)
					bad++
					continue
				}
				if i == 0 || i == mutations {
					restores++
					if err := checkRestoresEverywhere(c, src, r, 3); err != nil {
						t.Errorf("%s restore: %v\ninput: %q", rel, err, src)
						bad++
					}
				}
			}
		}
	}
	if grammars < 20 && stride == 1 {
		t.Errorf("only %d grammars compared; expected many more", grammars)
	}
	t.Logf("compared %d grammars: %d inputs, %d restore runs", grammars, comparisons, restores)
}
